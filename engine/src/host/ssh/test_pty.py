# Runs a command in a new terminal, as sshd does. Arguments: columns, rows and the command.
import fcntl, os, pty, select, struct, sys, termios

cols, rows, command = sys.argv[1:]
pid, terminal = pty.fork()
if pid == 0:
    # The parent sets the size first.
    os.read(0, 1)
    os.execv("/bin/bash", ["bash", "-c", command])
fcntl.ioctl(terminal, termios.TIOCSWINSZ, struct.pack("HHHH", int(rows), int(cols), 0, 0))
os.write(terminal, b"\n")
while True:
    ready = select.select([0, terminal], [], [])[0]
    if terminal in ready:
        try:
            data = os.read(terminal, 65536)
        except OSError:
            break
        os.write(1, data)
    if 0 in ready:
        data = os.read(0, 65536)
        if not data:
            break
        while data:
            data = data[os.write(terminal, data):]
os.close(terminal)
sys.exit(os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]) & 255)
