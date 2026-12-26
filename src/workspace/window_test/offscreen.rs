//! Offscreen pixels for the window test on Linux, where GPUI does not implement
//! `Window::render_to_image`.
//!
//! The wrapped platform opens real windows for size, focus, full screen and input. Only the
//! drawing differs: glyphs and images go to the atlas of GPUI's headless renderer, which shares
//! its code with the renderer of a window. The window itself stays blank on the screen.
use futures_channel::oneshot::Receiver;
use gpui::*;
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle as RawWindow,
};
use std::cell::RefCell;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// Implement trait methods by calling the wrapped value.
macro_rules! forward {
    ($(fn $name:ident(&self $(, $arg:ident: $type:ty)*) $(-> $result:ty)?;)*) => {
        $(fn $name(&self $(, $arg: $type)*) $(-> $result)? {
            self.inner.$name($($arg),*)
        })*
    };
    ($(fn $name:ident(&mut self $(, $arg:ident: $type:ty)*) $(-> $result:ty)?;)*) => {
        $(fn $name(&mut self $(, $arg: $type)*) $(-> $result)? {
            self.inner.$name($($arg),*)
        })*
    };
}

pub(super) fn application() -> Application {
    Application::with_platform(Rc::new(Offscreen {
        inner: gpui_platform::current_platform(false),
    }))
}

struct Offscreen {
    inner: Rc<dyn Platform>,
}

impl Platform for Offscreen {
    fn open_window(
        &self,
        handle: AnyWindowHandle,
        options: WindowParams,
    ) -> Result<Box<dyn PlatformWindow>> {
        let renderer = gpui_platform::current_headless_renderer()?
            .expect("GPUI has a headless renderer on Linux");
        Ok(Box::new(OffscreenWindow {
            inner: self.inner.open_window(handle, options)?,
            renderer: RefCell::new(renderer),
        }))
    }

    forward! {
        fn platform_info(&self) -> PlatformInfo;
        fn background_executor(&self) -> BackgroundExecutor;
        fn foreground_executor(&self) -> ForegroundExecutor;
        fn text_system(&self) -> Arc<dyn PlatformTextSystem>;
        fn run(&self, on_finish_launching: Box<dyn FnOnce()>);
        fn quit(&self);
        fn set_initial_windowing(&self, request: WindowingRequest);
        fn request_windowing(&self, request: WindowingRequest) -> Task<Result<()>>;
        fn restart(&self, binary_path: Option<PathBuf>, arguments: Vec<OsString>);
        fn activate(&self, ignoring_other_apps: bool);
        fn hide(&self);
        fn hide_other_apps(&self);
        fn unhide_other_apps(&self);
        fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>>;
        fn primary_display(&self) -> Option<Rc<dyn PlatformDisplay>>;
        fn on_displays_changed(&self, callback: Box<dyn FnMut()>);
        fn active_window(&self) -> Option<AnyWindowHandle>;
        fn window_stack(&self) -> Option<Vec<AnyWindowHandle>>;
        fn window_appearance(&self) -> WindowAppearance;
        fn button_layout(&self) -> Option<WindowButtonLayout>;
        fn text_scale_factor(&self) -> f32;
        fn on_text_scale_factor_change(&self, callback: Box<dyn FnMut()>);
        fn open_url(&self, url: &str);
        fn on_open_urls(&self, callback: Box<dyn FnMut(Vec<String>)>);
        fn register_url_scheme(&self, url: &str) -> Task<Result<()>>;
        fn prompt_for_paths(&self, options: PathPromptOptions) -> Receiver<Result<Option<Vec<PathBuf>>>>;
        fn prompt_for_new_path(&self, directory: &Path, suggested_name: Option<&str>) -> Receiver<Result<Option<PathBuf>>>;
        fn can_select_mixed_files_and_dirs(&self) -> bool;
        fn reveal_path(&self, path: &Path);
        fn open_with_system(&self, path: &Path);
        fn on_quit(&self, callback: Box<dyn FnMut() -> bool>);
        fn on_reopen(&self, callback: Box<dyn FnMut()>);
        fn on_system_sleep(&self, callback: Box<dyn FnMut()>);
        fn on_system_wake(&self, callback: Box<dyn FnMut()>);
        fn set_menus(&self, menus: Vec<Menu>, keymap: &Keymap);
        fn get_menus(&self) -> Option<Vec<OwnedMenu>>;
        fn set_dock_menu(&self, menu: Vec<MenuItem>, keymap: &Keymap);
        fn on_app_menu_action(&self, callback: Box<dyn FnMut(&dyn Action)>);
        fn on_will_open_app_menu(&self, callback: Box<dyn FnMut()>);
        fn on_validate_app_menu_command(&self, callback: Box<dyn FnMut(&dyn Action) -> bool>);
        fn thermal_state(&self) -> ThermalState;
        fn on_thermal_state_change(&self, callback: Box<dyn FnMut()>);
        fn prevent_idle_sleep(&self, reason: &str) -> Task<Result<ActivityGuard>>;
        fn power_mode(&self) -> PowerMode;
        fn on_power_mode_change(&self, callback: Box<dyn FnMut()>);
        fn set_app_identity(&self, identifier: &str, name: &str);
        fn show_system_notification(&self, notification: SystemNotification);
        fn dismiss_system_notification(&self, tag: &str) -> Task<()>;
        fn on_system_notification_response(&self, callback: Box<dyn FnMut(SystemNotificationResponse)>);
        fn compositor_name(&self) -> &'static str;
        fn graphical_environment(&self) -> Option<GraphicalEnvironment>;
        fn app_path(&self) -> Result<PathBuf>;
        fn path_for_auxiliary_executable(&self, name: &str) -> Result<PathBuf>;
        fn set_cursor_style(&self, style: CursorStyle);
        fn hide_cursor_until_mouse_moves(&self);
        fn is_cursor_visible(&self) -> bool;
        fn should_auto_hide_scrollbars(&self) -> bool;
        fn read_from_clipboard(&self) -> Option<ClipboardItem>;
        fn write_to_clipboard(&self, item: ClipboardItem);
        fn read_from_clipboard_async(&self) -> Task<Result<Option<ClipboardItem>, ClipboardReadError>>;
        fn read_from_primary(&self) -> Option<ClipboardItem>;
        fn write_to_primary(&self, item: ClipboardItem);
        fn write_credentials(&self, url: &str, username: &str, password: &[u8]) -> Task<Result<()>>;
        fn read_credentials(&self, url: &str) -> Task<Result<Option<(String, Vec<u8>)>>>;
        fn delete_credentials(&self, url: &str) -> Task<Result<()>>;
        fn keyboard_layout(&self) -> Box<dyn PlatformKeyboardLayout>;
        fn keyboard_mapper(&self) -> Rc<dyn PlatformKeyboardMapper>;
        fn on_keyboard_layout_change(&self, callback: Box<dyn FnMut()>);
    }
}

struct OffscreenWindow {
    inner: Box<dyn PlatformWindow>,
    renderer: RefCell<Box<dyn PlatformHeadlessRenderer>>,
}

impl HasWindowHandle for OffscreenWindow {
    fn window_handle(&self) -> Result<RawWindow<'_>, HandleError> {
        self.inner.window_handle()
    }
}

impl HasDisplayHandle for OffscreenWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        self.inner.display_handle()
    }
}

impl PlatformWindow for OffscreenWindow {
    /// The scene refers to the atlas of the headless renderer, so the window cannot show it. An
    /// empty one still presents a frame, without which Wayland neither maps nor focuses a window.
    fn draw(&self, _: &Scene) {
        self.inner.draw(&Scene::default());
    }

    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.renderer.borrow().sprite_atlas()
    }

    fn render_to_image(&self, scene: &Scene) -> Result<image::RgbaImage> {
        let size = self.content_size().to_device_pixels(self.scale_factor());
        self.renderer
            .borrow_mut()
            .render_scene_to_image(scene, size)
    }

    // Accessibility stays off, because its types come from a crate that ZoneTerm does not use.
    forward! {
        fn bounds(&self) -> Bounds<Pixels>;
        fn is_maximized(&self) -> bool;
        fn window_bounds(&self) -> WindowBounds;
        fn inner_window_bounds(&self) -> WindowBounds;
        fn content_size(&self) -> Size<Pixels>;
        fn scale_factor(&self) -> f32;
        fn appearance(&self) -> WindowAppearance;
        fn display(&self) -> Option<Rc<dyn PlatformDisplay>>;
        fn mouse_position(&self) -> Point<Pixels>;
        fn modifiers(&self) -> Modifiers;
        fn capslock(&self) -> Capslock;
        fn prompt(&self, level: PromptLevel, message: &str, detail: Option<&str>, answers: &[PromptButton]) -> Option<Receiver<usize>>;
        fn activate(&self);
        fn request_attention(&self);
        fn is_active(&self) -> bool;
        fn visibility(&self) -> WindowVisibility;
        fn is_hovered(&self) -> bool;
        fn background_appearance(&self) -> WindowBackgroundAppearance;
        fn set_background_appearance(&self, appearance: WindowBackgroundAppearance);
        fn is_subpixel_rendering_supported(&self) -> bool;
        fn minimize(&self);
        fn zoom(&self);
        fn toggle_fullscreen(&self);
        fn is_fullscreen(&self) -> bool;
        fn frame_waker(&self) -> Option<Rc<dyn Fn()>>;
        fn schedule_frame(&self);
        fn on_request_frame(&self, callback: Box<dyn FnMut(RequestFrameOptions)>);
        fn on_input(&self, callback: Box<dyn FnMut(PlatformInput) -> DispatchEventResult>);
        fn on_active_status_change(&self, callback: Box<dyn FnMut(bool)>);
        fn on_visibility_change(&self, callback: Box<dyn FnMut(WindowVisibility)>);
        fn on_hover_status_change(&self, callback: Box<dyn FnMut(bool)>);
        fn on_resize(&self, callback: Box<dyn FnMut(Size<Pixels>, f32)>);
        fn on_moved(&self, callback: Box<dyn FnMut()>);
        fn on_display_changed(&self, callback: Box<dyn FnMut()>);
        fn on_should_close(&self, callback: Box<dyn FnMut() -> bool>);
        fn on_close(&self, callback: Box<dyn FnOnce()>);
        fn on_hit_test_window_control(&self, callback: Box<dyn FnMut() -> Option<WindowControlArea>>);
        fn on_appearance_changed(&self, callback: Box<dyn FnMut()>);
        fn on_button_layout_changed(&self, callback: Box<dyn FnMut()>);
        fn show_window_menu(&self, position: Point<Pixels>);
        fn start_window_move(&self);
        fn start_window_resize(&self, edge: ResizeEdge);
        fn can_start_external_drag(&self) -> bool;
        fn start_external_drag(&self, payload: &ExternalDragPayload) -> bool;
        fn set_input_region(&self, region: Option<&[Bounds<Pixels>]>);
        fn window_decorations(&self) -> Decorations;
        fn request_decorations(&self, decorations: WindowDecorations);
        fn window_controls(&self) -> WindowControls;
        fn set_client_inset(&self, inset: Pixels);
        fn set_client_corner_radii(&self, radii: Corners<Pixels>);
        fn update_ime_position(&self, bounds: Bounds<Pixels>);
        fn gpu_specs(&self) -> Option<GpuSpecs>;
        fn play_system_bell(&self);
    }

    forward! {
        fn resize(&mut self, size: Size<Pixels>);
        fn set_input_handler(&mut self, input_handler: PlatformInputHandler);
        fn take_input_handler(&mut self) -> Option<PlatformInputHandler>;
        fn set_title(&mut self, title: &str);
        fn set_app_id(&mut self, app_id: &str);
        fn map_window(&mut self) -> Result<()>;
    }
}
