//! Private Wayland protocols of the JiuXiao desktop.

/// `jiuxiao_placement_v1`, for applications.
#[cfg(feature = "client")]
pub mod placement_client {
    use wayland_client;
    use wayland_protocols::xdg::shell::client::xdg_toplevel;

    pub mod __interfaces {
        use wayland_client::backend as wayland_backend;
        use wayland_protocols::xdg::shell::client::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocol/jiuxiao-placement-v1.xml");
    }
    use self::__interfaces::*;

    wayland_scanner::generate_client_code!("protocol/jiuxiao-placement-v1.xml");
}

/// `jiuxiao_placement_v1`, for the compositor.
#[cfg(feature = "server")]
pub mod placement_server {
    use wayland_protocols::xdg::shell::server::xdg_toplevel;
    use wayland_server;

    pub mod __interfaces {
        use wayland_protocols::xdg::shell::server::__interfaces::*;
        use wayland_server::backend as wayland_backend;
        wayland_scanner::generate_interfaces!("protocol/jiuxiao-placement-v1.xml");
    }
    use self::__interfaces::*;

    wayland_scanner::generate_server_code!("protocol/jiuxiao-placement-v1.xml");
}
