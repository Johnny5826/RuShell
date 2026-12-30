# fs-ui-kit · GPUI 0.3.0

在 application().run 的闭包里先调用一次 fs_ui_kit::init(cx, Some(&assets_dir))。安装程序可传 None。

- pub use gpui
- Palette::{window,panel,content,border,text,muted,accent,accent_light,error,success,warning,hover,selection}() -> gpui::Rgba
- UI_FONT = "Microsoft YaHei UI"，DEFAULT_MONO = "DejaVu Sans Mono"。mono_font(family: &str) -> SharedString 接受字体族或随附的 TTF 文件名。
- IconCache::new(icons_dir: PathBuf)，image(&mut self, name: &str) -> Option<Arc<RenderImage>>。用 img(image).size(px(16.)) 或 cache.icon("folder.png", 16.)。render_image(image::RgbaImage) -> Arc<RenderImage> 供背景图复用。
- let field = cx.new(|cx| TextInput::new("提示", "", false, cx))。四个参数依次为 impl Into<SharedString>、impl Into<String>、masked: bool、&mut Context<Self>。父元素控制宽度，控件高 28px。
- field.read(cx).value(cx) -> String，field.read(cx).handle(cx) -> FocusHandle，也实现 Focusable。用 window.focus(&field.focus_handle(cx), cx) 聚焦。
- field.update(cx, |input, cx| input.set_value("值", cx))，另有 set_masked(bool, cx)、set_placeholder(impl Into<SharedString>, cx)。程序赋值只重绘，用户编辑才发 Changed。
- 用 cx.subscribe(&field, |this, _, event: &TextInputEvent, cx| ...) 订阅 Changed(String)、Submit(String)、Cancel。控件上下文 TextInput，只响应当前焦点。密码框禁用复制、剪切。
