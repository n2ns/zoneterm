import { createEffect } from "solid-js";

// Observe this TUI's selected route, never a directory-wide session list.
export default {
    id: "n2n-terminal",
    setup(api) {
        let previous, state, title;
        const send = (event, value) => {
            const packet = foreground("opencode", event, value);
            if (!packet) return false;
            writeSync(1, packet);
            return true;
        };
        createEffect(() => {
            try {
                const route = api.ui.router.current();
                const id = route.type === "session" ? route.sessionID : "";
                const info = id && api.data.session.get(id);
                const current = info && !info.parentID && /^ses_[a-zA-Z0-9]+$/.test(id) ? id : "";
                const opened = current !== previous;
                if (opened) {
                    if (!send("route", current)) return;
                    previous = current;
                    state = title = "";
                }
                if (!current) return;
                const tab = api.ui.tabs.list().find(t => t.sessionID === id);
                const status = api.data.session.status(id);
                const next = tab?.attention ? "waiting"
                    : tab?.busy || status === "running" ? "running"
                    : info.outcome === "failed" ? "failed"
                    : info.outcome === "succeeded" ? "done" : "clear";
                // Opening a conversation does not complete its last turn again.
                if (opened && (next === "done" || next === "failed")) state = next;
                if (next !== state && send(next, id)) state = next;
                const label = Array.from(info.title || "").slice(0, 128).join("");
                if (label !== title && send("title", id + ";" + Buffer.from(label).toString("base64"))) title = label;
            } catch {
                // A missing route or disconnected PTY must not interrupt the client.
            }
        });
    },
};
