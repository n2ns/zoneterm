import { createHash } from "node:crypto";
import { readFileSync, writeSync } from "node:fs";

// As `sign` in protocol/src/reports.rs.
function sign(body, key) {
    return body + ":" + createHash("sha256").update(body + ":" + key).digest("hex");
}

// The extension can start before the PTY watcher sees the new process group.
function foreground(client, state, id) {
    try {
        // On Windows, the wrapper that started the client stands for its process group.
        let group = process.env.N2N_GROUP;
        if (process.platform !== "win32") {
            const stat = readFileSync("/proc/self/stat", "utf8");
            const fields = stat.slice(stat.lastIndexOf(")") + 2).split(" ");
            group = fields[2];
            if (group !== fields[5]) return "";
        }
        if (!(Number(group) > 1)) return "";
        const key = readFileSync(process.env.N2N_DIR + "/token", "utf8");
        const body = "source:" + client + ":" + group + ":" + state + ":" + id;
        return "\x1b]7506;" + sign(body, key) + "\x07";
    } catch {
        return "";
    }
}
