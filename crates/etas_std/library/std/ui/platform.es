module std.ui;

import std.fs.{Region, WorkspacePath};

public alias TransferData = Map<string, bytes>;
public type DropEvent = { at: Point, data: TransferData };
public type FileDialog = { title: string, extensions: Array<string>, suggested_name: Option<string> };
public type NotificationOptions = { title: string, body: string };
public type MenuItem = { id: u64, label: string, enabled: bool = true, children: Array<MenuItem> };
public type AccessibilityUpdate = {
    root: u64, focus: Option<u64>, changed: Array<AccessibleNode>, removed: Array<u64>,
};
public type AccessibleNode = {
    id: u64, role: string, label: string, value: Option<string>, bounds: Rect,
    children: Array<u64>, actions: Set<string>,
};
public type AccessibilityAction = { id: u64, action: string, value: Option<string> };

impl Window {
    public flow start_drag(self, data: TransferData) -> unit ![Error<UiError>] {
        return perform std.effects.Ui::start_drag(self, data);
    }

    public flow set_menu(self, items: Array<MenuItem>) -> unit ![Error<UiError>] {
        return perform std.effects.Ui::set_menu(self, items);
    }

    public flow update_accessibility(self, delta: AccessibilityUpdate) -> unit ![Error<UiError>] {
        return perform std.effects.Ui::update_accessibility(self, delta);
    }
}

impl App {
    public flow open_file_dialog<R ~ Region>(self, root: WorkspacePath<R>, options: FileDialog) -> Option<WorkspacePath<R>> ![Error<UiError>] {
        return perform std.effects.Ui::open_file_dialog<R>(self, root, options);
    }

    public flow save_file_dialog<R ~ Region>(self, root: WorkspacePath<R>, options: FileDialog) -> Option<WorkspacePath<R>> ![Error<UiError>] {
        return perform std.effects.Ui::save_file_dialog<R>(self, root, options);
    }

    public flow notify(self, options: NotificationOptions) -> unit ![Error<UiError>] {
        return perform std.effects.Notification::show(self, options);
    }
}
