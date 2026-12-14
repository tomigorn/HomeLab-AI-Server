"""
title: 📌 Keep this chat (pin / unpin)
description: One-click pin for chats with the uncensored model: pinned chats are never deleted by the 7-day purge. Press again to unpin. Only the owner of the chat can toggle it.
version: 1.0.0
"""

ICON = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAYAAACqaXHeAAABKElEQVR42u2bSw6DQAxDOQ33P1Dv0qq7StCPSpzYY0diz3uZGSAk25aYjdu+3y0g/70soWVlIKAlZHSC04mYhB+VwAA+JoIRvk0CMzxcggI8TIISfLmEiZt/BoWETuBv0S6BBbxCBKWAKwEXwAwPl8C69Nu2ggI8bBWoZB+2CiLAWYAafLkEprc+JPyoAIbsnwpwWv6nEhThZQQwwrcJQIa1gPJiicvB1yqAFfwggOUARNQExyVMZVduCywn4BWMER4q4BPYNDRcABNguwAl+HIBavCln8QMB9pYQUQx82UCVOFLCqNLwv8qQBn+sgB1+Eu/xyzg3wlQfNTR/yKnb5qyho+AhSRYNkku0SyZdtk0TKdlPkMTGZ3J4FTG5zJEaT1Gm+lxcDwA8uNQmj2y8HAAAAAASUVORK5CYII="

PINNED_TEXT = "📌 Pinned: this chat is kept."
UNPINNED_TEXT = "Unpinned: this chat is deleted 7 days after its last message."


class Action:
    icon_url = ICON

    async def action(self, body: dict, __user__: dict | None = None, __event_emitter__=None) -> None:
        from open_webui.models.chats import Chats

        async def say(kind: str, text: str) -> None:
            if __event_emitter__:
                await __event_emitter__({"type": "notification", "data": {"type": kind, "content": text}})

        chat_id = (body or {}).get("chat_id") or ""
        user_id = (__user__ or {}).get("id") or ""
        chat = await Chats.get_chat_by_id_and_user_id(chat_id, user_id) if chat_id and user_id else None
        if chat is None:
            await say("error", "This chat cannot be pinned (not saved yet, or not yours).")
            return
        chat = await Chats.toggle_chat_pinned_by_id(chat_id)
        if chat is None:
            await say("error", "Pinning failed. Use the chat menu in the sidebar (Pin).")
            return
        await say("success", PINNED_TEXT if chat.pinned else UNPINNED_TEXT)
