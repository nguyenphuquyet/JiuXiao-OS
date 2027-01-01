//! Turns widget [`Node`]s into an AccessKit tree and, on Linux, publishes it on
//! the AT-SPI bus. Assistive technology requests come back as [`Request`]s.

use accesskit::{Action, ActionRequest, Node as AkNode, NodeId, Rect, Role as AkRole, Toggled,
    TreeId, TreeInfo, TreeUpdate};
use jiuxiao_ui::controls::interact::{Node, Role};

const ROOT: NodeId = NodeId(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Activate(u32),
    Focus(u32),
    Step(u32, i8),
}

fn node_id(id: u32) -> NodeId {
    NodeId(u64::from(id) + 1)
}

pub fn tree(title: &str, nodes: &[Node], focus: Option<u32>) -> TreeUpdate {
    let mut root = AkNode::new(AkRole::Window);
    root.set_label(title);
    root.set_children(nodes.iter().map(|n| node_id(n.id)).collect::<Vec<_>>());
    let mut out = vec![(ROOT, root)];
    for n in nodes {
        let mut node = AkNode::new(match n.role {
            Role::Button => AkRole::Button,
            Role::Switch => AkRole::Switch,
            Role::Checkbox => AkRole::CheckBox,
            Role::Slider => AkRole::Slider,
            Role::Tab => AkRole::Tab,
            Role::MenuItem => AkRole::MenuItem,
            Role::TextField => AkRole::TextInput,
            Role::Radio => AkRole::RadioButton,
            Role::ListItem => AkRole::ListItem,
            Role::Text => AkRole::Label,
        });
        let r = n.rect;
        node.set_bounds(Rect::new(r.x.into(), r.y.into(), (r.x + r.width).into(), (r.y + r.height).into()));
        // AT-SPI takes the text of a label from its value.
        if n.role == Role::Text {
            node.set_value(n.label.clone());
        } else {
            node.set_label(n.label.clone());
            if !n.disabled {
                node.add_action(Action::Click);
                node.add_action(Action::Focus);
            }
        }
        if n.disabled {
            node.set_disabled();
        }
        if let Some(checked) = n.checked {
            if n.role == Role::Tab {
                node.set_selected(checked);
            } else {
                node.set_toggled(Toggled::from(checked));
            }
        }
        if let Some(value) = &n.value {
            node.set_value(value.clone());
        }
        if n.role == Role::Slider {
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
        }
        out.push((node_id(n.id), node));
    }
    let focus = focus.filter(|id| nodes.iter().any(|n| n.id == *id)).map_or(ROOT, node_id);
    TreeUpdate { nodes: out, tree: Some(TreeInfo::new(ROOT)), tree_id: TreeId::ROOT, focus }
}

pub fn request(action: &ActionRequest) -> Option<Request> {
    let id = u32::try_from(action.target_node.0.checked_sub(1)?).ok()?;
    match action.action {
        Action::Click => Some(Request::Activate(id)),
        Action::Focus => Some(Request::Focus(id)),
        Action::Increment => Some(Request::Step(id, 1)),
        Action::Decrement => Some(Request::Step(id, -1)),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
mod unix {
    use std::sync::{mpsc, Arc, Mutex};

    use super::*;

    type Latest = Arc<Mutex<Option<TreeUpdate>>>;

    struct Activation(Latest);
    impl accesskit::ActivationHandler for Activation {
        fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
            self.0.lock().ok()?.clone()
        }
    }
    struct Actions(mpsc::Sender<Request>);
    impl accesskit::ActionHandler for Actions {
        fn do_action(&mut self, action: ActionRequest) {
            if let Some(request) = request(&action) {
                let _ = self.0.send(request);
            }
        }
    }
    struct Deactivation;
    impl accesskit::DeactivationHandler for Deactivation {
        fn deactivate_accessibility(&mut self) {}
    }

    pub struct Bridge {
        adapter: accesskit_unix::Adapter,
        latest: Latest,
        requests: mpsc::Receiver<Request>,
    }

    impl Default for Bridge {
        fn default() -> Self {
            let latest = Latest::default();
            let (send, requests) = mpsc::channel();
            let adapter = accesskit_unix::Adapter::new(Activation(latest.clone()), Actions(send), Deactivation);
            Self { adapter, latest, requests }
        }
    }

    impl Bridge {
        /// Call after each frame.
        pub fn update(&mut self, title: &str, nodes: &[Node], focus: Option<u32>) {
            let update = tree(title, nodes, focus);
            if let Ok(mut latest) = self.latest.lock() {
                *latest = Some(update.clone());
            }
            self.adapter.update_if_active(|| update);
        }

        pub fn window_focus(&mut self, focused: bool) {
            self.adapter.update_window_focus_state(focused);
        }

        pub fn requests(&self) -> impl Iterator<Item = Request> + '_ {
            self.requests.try_iter()
        }
    }
}
#[cfg(target_os = "linux")]
pub use unix::Bridge;

#[cfg(test)]
mod tests {
    use super::*;
    use jiuxiao_ui::window::RectF;

    #[test]
    fn nodes_become_children_with_state_and_actions() {
        let r = RectF::new(0.0, 0.0, 10.0, 10.0);
        let nodes = [Node { checked: Some(true), ..Node::new(0, r, Role::Switch, "Wi-Fi") },
            Node::new(7, r, Role::Text, "Song")];
        let update = tree("Center", &nodes, Some(0));
        assert_eq!(update.nodes.len(), 3);
        assert_eq!(update.focus, NodeId(1));
        assert_eq!(update.nodes[1].1.toggled(), Some(Toggled::True));
        assert!(!update.nodes[2].1.supports_action(Action::Click));
        let click = ActionRequest { action: Action::Click, target_tree: TreeId::ROOT, target_node: NodeId(1), data: None };
        assert_eq!(request(&click), Some(Request::Activate(0)));
        assert_eq!(request(&ActionRequest { target_node: ROOT, ..click }), None);
    }
}
