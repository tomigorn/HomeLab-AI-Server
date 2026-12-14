"""
title: Delete watch
description: Sets a flag in the data volume whenever something is deleted (chat, message, file, folder, user), so the ai-purge-deleted timer removes the leftovers and rewrites the database files within 2 minutes.
version: 1.0.0
"""

import os

FLAG = "/app/backend/data/cache/purge-pending"


class Event:
    async def event(self, __event_name__: str = "") -> None:
        if __event_name__.endswith("deleted"):
            os.makedirs(os.path.dirname(FLAG), exist_ok=True)
            with open(FLAG, "a"):
                pass
