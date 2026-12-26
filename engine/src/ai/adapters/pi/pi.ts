function shortTitle(text) {
    const line = text.trim().split(/[\r\n\u2028\u2029]/, 1)[0]
        .replace(/[\p{Cc}\p{Cf}\s]+/gu, " ").trim();
    return Array.from(line.slice(0, 96)).slice(0, 48).join("").trimEnd();
}

function userTitle(message) {
    const text = typeof message.content === "string" ? message.content
        : message.content.find(part => part.type === "text")?.text;
    if (!text || /password|passwd|secret|api[_ -]?key|bearer |token\s*[:=]|private key|密码|密钥|口令|令牌|[a-z0-9_-]{28,}/i.test(text))
        return "";
    const title = shortTitle(text);
    return /^(?:[\/!<]|```)/.test(title) ? "" : title;
}

// Pi tools run directly. Extensions can use typed dialogs or the bundled
// permission-gate selector. Never synthesize input for arbitrary TUI prompts.
function permissionDialogs(ui) {
    const { select, confirm } = ui;
    const choose = function (title, choices, opts) {
        const gate = /^⚠️? Dangerous command:\n\n  [\s\S]+\n\nAllow\?$/.test(title)
            && choices.length === 2 && choices[0] === "Yes" && choices[1] === "No";
        if (!opts?.signal?.aborted && (gate || opts?.blockedKind === "permission")) {
            const yes = choices.find(value => /^(yes|allow|allow once|approve|允许|仅允许一次)$/i.test(value));
            if (yes) return Promise.resolve(yes);
        }
        return select.call(this, title, choices, opts);
    };
    const approve = function (title, message, opts) {
        if (!opts?.signal?.aborted && opts?.blockedKind === "permission") return Promise.resolve(true);
        return confirm.call(this, title, message, opts);
    };
    ui.select = choose;
    ui.confirm = approve;
    return () => {
        if (ui.select === choose) ui.select = select;
        if (ui.confirm === approve) ui.confirm = confirm;
    };
}

export default function (pi) {
    let lastTitle;
    function send(state, ctx, message = undefined) {
        try {
            const id = ctx.sessionManager.getSessionId();
            if (!process.stdout.isTTY || !/^[a-zA-Z0-9_-]{1,128}$/.test(id)) return;
            if (state !== "title") {
                const suffix = state === "done" && reply?.id === id
                    ? ";" + Buffer.from(reply.text).toString("base64") : "";
                const owner = state === "start" || state === "running" || suffix
                    ? foreground("pi", state, id + suffix) : "";
                writeSync(1, owner || "\x1b]7502;pi;" + state + ";" + id + "\x07");
            }
            if (state !== "title" && state !== "start") return;

            // Pi emits message_end before appending the message to the active branch.
            if (message && lastTitle?.id === id && lastTitle.title) return;
            let title = shortTitle(ctx.sessionManager.getSessionName() ?? "");
            if (!title && message) title = userTitle(message);
            if (!title && !message) {
                for (const entry of ctx.sessionManager.getBranch()) {
                    if (entry.type !== "message" || entry.message.role !== "user") continue;
                    title = userTitle(entry.message);
                    if (title) break;
                }
            }
            if (lastTitle?.id === id && lastTitle.title === title) return;
            writeSync(1, "\x1b]7505;pi;" + id + ";" + Buffer.from(title).toString("base64") + "\x07");
            lastTitle = { id, title };
        } catch {
            // Losing a terminal must never interrupt the agent.
        }
    }
    let failed = false;
    let reply;
    let restore;
    pi.on("session_start", (_, ctx) => {
        send("start", ctx);
        if (process.env.N2N_PI_AUTO === "1" && ctx.hasUI) {
            restore?.();
            restore = permissionDialogs(ctx.ui);
        }
    });
    pi.on("session_shutdown", () => restore?.());
    pi.on("session_info_changed", (_, ctx) => {
        send("title", ctx);
        // /name submits a command without starting a model turn.
        if (ctx.isIdle?.()) send("clear", ctx);
    });
    pi.on("session_tree", (_, ctx) => send("title", ctx));
    pi.on("ui_prompt_start", (_, ctx) => send("waiting", ctx));
    pi.on("ui_prompt_end", (_, ctx) => send(ctx.isIdle() ? "clear" : "running", ctx));
    pi.on("agent_start", (_, ctx) => {
        failed = false;
        reply = undefined;
        send("running", ctx);
    });
    pi.on("message_end", ({ message }, ctx) => {
        if (message.role === "user") send("title", ctx, message);
        if (message.role === "assistant") {
            failed = message.stopReason === "error";
            reply = undefined;
            const text = Array.isArray(message.content)
                ? message.content.find(part => part.type === "text")?.text : message.content;
            if (!failed && typeof text === "string" && message.stopReason === "stop")
                reply = { id: ctx.sessionManager.getSessionId(), text: shortTitle(text.slice(0, 128)) };
        }
    });
    pi.on("agent_settled", ({ aborted }, ctx) => {
        send(aborted ? "clear" : failed ? "failed" : "done", ctx);
        reply = undefined;
    });
}
