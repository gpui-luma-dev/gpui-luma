use gpui::{Context, Entity};
use lucide_svg_static::Icon;
use xgpui_luma::controls::sidebar::SidebarControl;
use xgpui_luma_look_shadcn::{ShadcnLook, Sidebar};
use super::ChatShell;

pub(super) fn navigation(look: &ShadcnLook, cx: &mut Context<ChatShell>) -> Entity<SidebarControl> {
    let mut actions = Sidebar::menu("actions");
    for (id, title, icon) in [
        ("new", "New chat", Icon::SquarePen),
        ("space", "Space", Icon::Layers),
        ("review", "Code Review", Icon::GitPullRequest),
        ("plugins", "Plugins", Icon::Puzzle),
        ("more", "More", Icon::LayoutGrid),
    ] {
        actions = actions.item(Sidebar::menu_item(id, title).icon(icon));
    }
    let mut projects = Sidebar::menu("projects");
    for (id, title, chats) in [
        (
            "xgpui",
            "xgpui",
            ["Explore window controls", "Review keyboard navigation", "Compare rendering backends"],
        ),
        ("luma", "xgpui-luma", ["Build a sidebar shell", "Review SDK controls", "Design a color picker"]),
    ] {
        let mut sub = Sidebar::menu_sub();
        for chat in chats {
            sub = sub.item(Sidebar::menu_item(chat, chat));
        }
        projects = projects.item(Sidebar::menu_item(id, title).icon(Icon::FolderOpen).expanded(true).sub(sub));
    }
    Sidebar::new("chat-sidebar")
        .look(look)
        .auto_hide_scrollbar(true)
        .on_activate(cx, |shell, _, cx| shell.left.dismiss(cx))
        .sidebar(
            Sidebar::panel("navigation")
                .header(Sidebar::header().title("Chat"))
                .content(
                    Sidebar::content()
                        .group(Sidebar::group().menu(actions))
                        .group(Sidebar::group().label("Pinned").menu(projects))
                        .group(Sidebar::group().label("Recents").menu(
                            Sidebar::menu("recent").item(
                                Sidebar::menu_item("recent-chat", "Explore typography").icon(Icon::MessageCircle),
                            ),
                        )),
                )
                .footer(Sidebar::footer().child(Sidebar::menu_item("profile", "Local profile").icon(Icon::CircleUser))),
        )
        .spawn(cx)
}

pub(super) fn inspector(look: &ShadcnLook, cx: &mut Context<ChatShell>) -> Entity<SidebarControl> {
    let menu = Sidebar::menu("inspector-tools")
        .item(Sidebar::menu_item("files", "Files").icon(Icon::FolderOpen))
        .item(Sidebar::menu_item("changes", "Changes").icon(Icon::GitPullRequest))
        .item(Sidebar::menu_item("terminal", "Terminal").icon(Icon::SquareTerminal));
    Sidebar::new("chat-inspector-sidebar")
        .look(look)
        .auto_hide_scrollbar(true)
        .on_activate(cx, |shell, _, cx| shell.right.dismiss(cx))
        .sidebar(
            Sidebar::panel("inspector")
                .header(Sidebar::header().title("Inspector"))
                .content(Sidebar::content().group(Sidebar::group().menu(menu))),
        )
        .spawn(cx)
}
