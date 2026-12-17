//! What a tool asks of the app that runs it (Drawer): things a tool can't do alone, because
//! Drawer owns them (the tray menu, the Settings window, quitting).

/// A request from a tool to Drawer. Tools queue them; Drawer takes them after each event.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToolRequest {
    /// Open Drawer's Settings on this tool's page (for example from a `cropmark://settings` link).
    OpenSettings,
    /// What the tool shows in the tray menu changed (a shortcut, a check mark): build it again.
    MenuChanged,
}
