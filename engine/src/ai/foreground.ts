import { createHash } from "node:crypto";
import { readFileSync, writeSync } from "node:fs";

// As `sign` in protocol/src/reports.rs.
function sign(body, key) {
    return body + ":" + createHash("sha256").update(body + ":" + key).digest("hex");
}

// The extension can start before the PTY watcher sees the new process group.
function foreground(client, state, id) {
    try {
        const stat = readFileSync("/proc/self/stat", "utf8");
        const [, , group, , , active] = stat.slice(stat.lastIndexOf(")") + 2).split(" ");
        if (group !== active || Number(group) <= 1) return "";
        const key = readFileSync(process.env.N2N_DIR + "/token", "utf8");
        const body = "source:" + client + ":" + group + ":" + state + ":" + id;
        return "\x1b]7506;" + sign(body, key) + "\x07";
    } catch {
        return "";
    }
}
