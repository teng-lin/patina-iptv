//! Size the GTK video framebuffer to the output's physical pixels. GtkGLArea
//! uses the widget's integer scale, even on fractionally scaled monitors.

#[cfg(not(test))]
use nsh_platform_linux::gtk4::{self as gtk, glib, gsk, prelude::*};

#[cfg(not(test))]
pub(super) fn container() -> gtk::Box {
    let container = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    container.set_layout_manager(Some(glib::Object::new::<VideoLayout>()));
    container.set_can_target(false);
    container.set_hexpand(true);
    container.set_vexpand(true);

    // A monitor move from 125% to 150% leaves the widget's integer scale at 2.
    // Listen to the actual surface scale across unmap and context recreation.
    let listener = std::rc::Rc::new(std::cell::RefCell::new(None));
    let active = listener.clone();
    container.connect_realize(move |widget| {
        if let Some(surface) = widget.native().and_then(|native| native.surface()) {
            let weak = widget.downgrade();
            let handler = surface.connect_scale_notify(move |_| {
                if let Some(widget) = weak.upgrade() {
                    widget.queue_allocate();
                }
            });
            *active.borrow_mut() = Some((surface, handler));
        }
    });
    container.connect_unrealize(move |_| {
        if let Some((surface, handler)) = listener.borrow_mut().take() {
            surface.disconnect(handler);
        }
    });
    container
}

#[cfg(not(test))]
glib::wrapper! {
    pub struct VideoLayout(ObjectSubclass<layout::VideoLayout>) @extends gtk::LayoutManager;
}

#[cfg(not(test))]
mod layout {
    use super::*;
    use gtk::subclass::prelude::*;

    #[derive(Default)]
    pub struct VideoLayout;

    #[glib::object_subclass]
    impl ObjectSubclass for VideoLayout {
        const NAME: &'static str = "PatinaVideoLayout";
        type Type = super::VideoLayout;
        type ParentType = gtk::LayoutManager;
    }

    impl ObjectImpl for VideoLayout {}

    impl LayoutManagerImpl for VideoLayout {
        fn measure(
            &self,
            widget: &gtk::Widget,
            orientation: gtk::Orientation,
            for_size: i32,
        ) -> (i32, i32, i32, i32) {
            widget
                .first_child()
                .map_or((0, 0, -1, -1), |child| child.measure(orientation, for_size))
        }

        fn allocate(&self, widget: &gtk::Widget, width: i32, height: i32, _: i32) {
            let Some(child) = widget.first_child() else {
                return;
            };
            let Some(surface) = widget.native().and_then(|native| native.surface()) else {
                child.allocate(width, height, -1, None);
                return;
            };
            let (w, h) =
                framebuffer_allocation(width, height, surface.scale(), widget.scale_factor());
            if (w, h) == (width, height) {
                child.allocate(w, h, -1, None);
                return;
            }
            let transform =
                gsk::Transform::new().scale(width as f32 / w as f32, height as f32 / h as f32);
            child.allocate(w, h, -1, Some(transform));
        }
    }
}

/// GTK multiplies the child allocation by the integer scale to size its GL
/// buffers. Round up to cover every output pixel, then stretch the child back
/// over the exact original rectangle during composition.
fn framebuffer_allocation(
    width: i32,
    height: i32,
    surface_scale: f64,
    widget_scale: i32,
) -> (i32, i32) {
    if width == 0 || height == 0 || surface_scale == f64::from(widget_scale) {
        return (width, height);
    }
    let ratio = surface_scale / f64::from(widget_scale);
    let extent = |span| (f64::from(span) * ratio).ceil() as i32;
    (extent(width), extent(height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_fractional_surface_scales_in_wayland_protocol_units() {
        // Wayland expresses a preferred scale in 120ths. Include values such
        // as 110%, 133⅓%, and scales greater than GTK's 2x integer boundary.
        for units in 120..=480 {
            let scale = f64::from(units) / 120.0;
            let gtk_scale = scale.ceil() as i32;
            let (w, h) = framebuffer_allocation(1517, 833, scale, gtk_scale);
            for (logical, backing) in [(1517, w), (833, h)] {
                let required = f64::from(logical) * scale;
                let actual = f64::from(backing * gtk_scale);
                assert!(
                    actual >= required - 1e-9 && actual < required + f64::from(gtk_scale) + 1e-9,
                    "scale {units}/120, requested {required}, allocated {actual}"
                );
            }
        }
    }

    #[test]
    fn framebuffer_covers_output_pixels_at_fractional_and_integer_scales() {
        assert_eq!(framebuffer_allocation(1517, 1678, 1.25, 2), (949, 1049));
        assert_eq!(framebuffer_allocation(1416, 1248, 1.5, 2), (1062, 936));
        assert_eq!(framebuffer_allocation(517, 301, 1.75, 2), (453, 264));
        assert_eq!(framebuffer_allocation(517, 301, 2.0, 2), (517, 301));
        assert_eq!(framebuffer_allocation(0, 300, 1.25, 2), (0, 300));
        assert_eq!(framebuffer_allocation(1, 1, 1.25, 2), (1, 1));
    }
}
