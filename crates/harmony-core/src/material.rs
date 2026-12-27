//! Material tokens for translucent Harmony surfaces.
//!
//! These are descriptions consumed by the renderer. They do not claim that a
//! blur pass is free: each surface type gets its own hierarchy instead of one
//! global opacity/blur setting.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material {
    /// 0.0 (fully transparent) ..= 1.0 (opaque).
    pub opacity: f32,
    /// Logical blur radius in pixels. Zero disables a blur pass.
    pub blur_radius: f32,
    /// Backdrop saturation multiplier.
    pub saturation: f32,
    /// Straight-alpha tint applied over the blurred backdrop.
    pub tint: [u8; 4],
    /// Multiplier for tint brightness (1.0 leaves it unchanged).
    pub brightness: f32,
    /// 0.0 ..= 1.0 shadow strength.
    pub shadow_intensity: f32,
    pub corner_radius: f32,
    /// Fine grain amount, 0.0 ..= 1.0. Keep subtle.
    pub noise_intensity: f32,
}

impl Material {
    pub fn is_opaque(self) -> bool {
        self.opacity >= 0.999
    }

    /// Clamp all fields into safe rendering ranges.
    pub fn sanitized(self) -> Self {
        Self {
            opacity: self.opacity.clamp(0.0, 1.0),
            blur_radius: self.blur_radius.clamp(0.0, 96.0),
            saturation: self.saturation.clamp(0.0, 2.0),
            brightness: self.brightness.clamp(0.0, 2.0),
            shadow_intensity: self.shadow_intensity.clamp(0.0, 1.0),
            corner_radius: self.corner_radius.clamp(0.0, 64.0),
            noise_intensity: self.noise_intensity.clamp(0.0, 0.15),
            ..self
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaterialTokens {
    pub taskbar_light: Material,
    pub taskbar_dark: Material,
    pub launcher_scrim: Material,
    pub launcher_search: Material,
    pub control_center_light: Material,
    pub control_center_dark: Material,
    pub notification_light: Material,
    pub notification_dark: Material,
    pub widget_light: Material,
    pub widget_dark: Material,
    pub window_shadow: Material,
}

impl Default for MaterialTokens {
    fn default() -> Self {
        Self {
            taskbar_light: Material {
                opacity: 0.84,
                blur_radius: 28.0,
                saturation: 1.12,
                tint: [244, 246, 250, 255],
                brightness: 1.0,
                shadow_intensity: 0.12,
                corner_radius: 0.0,
                noise_intensity: 0.012,
            },
            taskbar_dark: Material {
                opacity: 0.78,
                blur_radius: 28.0,
                saturation: 1.08,
                tint: [26, 28, 34, 255],
                brightness: 1.0,
                shadow_intensity: 0.28,
                corner_radius: 0.0,
                noise_intensity: 0.012,
            },
            launcher_scrim: Material {
                opacity: 0.56,
                blur_radius: 48.0,
                saturation: 1.15,
                tint: [10, 12, 18, 255],
                brightness: 0.92,
                shadow_intensity: 0.0,
                corner_radius: 0.0,
                noise_intensity: 0.01,
            },
            launcher_search: Material {
                opacity: 0.86,
                blur_radius: 24.0,
                saturation: 1.05,
                tint: [34, 36, 44, 255],
                brightness: 1.0,
                shadow_intensity: 0.16,
                corner_radius: 22.0,
                noise_intensity: 0.0,
            },
            control_center_light: Material {
                opacity: 0.88,
                blur_radius: 40.0,
                saturation: 1.18,
                tint: [246, 247, 250, 255],
                brightness: 1.0,
                shadow_intensity: 0.22,
                corner_radius: 26.0,
                noise_intensity: 0.015,
            },
            control_center_dark: Material {
                opacity: 0.86,
                blur_radius: 40.0,
                saturation: 1.12,
                tint: [28, 30, 37, 255],
                brightness: 1.0,
                shadow_intensity: 0.34,
                corner_radius: 26.0,
                noise_intensity: 0.015,
            },
            notification_light: Material {
                opacity: 0.92,
                blur_radius: 32.0,
                saturation: 1.1,
                tint: [249, 250, 252, 255],
                brightness: 1.0,
                shadow_intensity: 0.2,
                corner_radius: 20.0,
                noise_intensity: 0.01,
            },
            notification_dark: Material {
                opacity: 0.9,
                blur_radius: 32.0,
                saturation: 1.05,
                tint: [31, 33, 40, 255],
                brightness: 1.0,
                shadow_intensity: 0.3,
                corner_radius: 20.0,
                noise_intensity: 0.01,
            },
            widget_light: Material {
                opacity: 0.94,
                blur_radius: 20.0,
                saturation: 1.08,
                tint: [250, 250, 252, 255],
                brightness: 1.0,
                shadow_intensity: 0.14,
                corner_radius: 18.0,
                noise_intensity: 0.008,
            },
            widget_dark: Material {
                opacity: 0.92,
                blur_radius: 20.0,
                saturation: 1.05,
                tint: [32, 34, 41, 255],
                brightness: 1.0,
                shadow_intensity: 0.24,
                corner_radius: 18.0,
                noise_intensity: 0.008,
            },
            window_shadow: Material {
                opacity: 0.0,
                blur_radius: 26.0,
                saturation: 1.0,
                tint: [0, 0, 0, 255],
                brightness: 1.0,
                shadow_intensity: 0.35,
                corner_radius: 12.0,
                noise_intensity: 0.0,
            },
        }
    }
}

impl MaterialTokens {
    pub fn taskbar(self, dark: bool) -> Material {
        if dark {
            self.taskbar_dark
        } else {
            self.taskbar_light
        }
    }

    pub fn control_center(self, dark: bool) -> Material {
        if dark {
            self.control_center_dark
        } else {
            self.control_center_light
        }
    }

    pub fn notification(self, dark: bool) -> Material {
        if dark {
            self.notification_dark
        } else {
            self.notification_light
        }
    }

    pub fn widget(self, dark: bool) -> Material {
        if dark {
            self.widget_dark
        } else {
            self.widget_light
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_respect_visual_hierarchy() {
        let tokens = MaterialTokens::default();
        assert!(tokens.taskbar_light.opacity < tokens.control_center_light.opacity);
        assert!(tokens.launcher_scrim.opacity < tokens.taskbar_light.opacity);
        assert!(tokens.control_center_light.blur_radius >= tokens.taskbar_light.blur_radius);
        assert!(tokens.notification_light.opacity >= 0.9);
        assert!(tokens.widget_light.corner_radius > tokens.window_shadow.corner_radius);
        assert!(tokens.taskbar_dark.opacity < tokens.taskbar_light.opacity);
    }

    #[test]
    fn all_materials_are_in_safe_ranges() {
        let tokens = MaterialTokens::default();
        for material in [
            tokens.taskbar_light,
            tokens.taskbar_dark,
            tokens.launcher_scrim,
            tokens.launcher_search,
            tokens.control_center_light,
            tokens.control_center_dark,
            tokens.notification_light,
            tokens.notification_dark,
            tokens.widget_light,
            tokens.widget_dark,
            tokens.window_shadow,
        ] {
            let clean = material.sanitized();
            assert_eq!(clean, material);
            assert!((0.0..=1.0).contains(&material.opacity));
            assert!(material.blur_radius <= 96.0);
            assert!(material.noise_intensity <= 0.15);
        }
    }

    #[test]
    fn sanitize_clamps_unsafe_values() {
        let material = Material {
            opacity: 2.0,
            blur_radius: -4.0,
            saturation: 9.0,
            tint: [0; 4],
            brightness: -1.0,
            shadow_intensity: 3.0,
            corner_radius: 400.0,
            noise_intensity: 2.0,
        }
        .sanitized();
        assert_eq!(material.opacity, 1.0);
        assert_eq!(material.blur_radius, 0.0);
        assert_eq!(material.saturation, 2.0);
        assert_eq!(material.brightness, 0.0);
        assert_eq!(material.shadow_intensity, 1.0);
        assert_eq!(material.corner_radius, 64.0);
        assert_eq!(material.noise_intensity, 0.15);
    }
}

