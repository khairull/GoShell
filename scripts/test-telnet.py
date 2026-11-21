"""Server Telnet uji (127.0.0.1) untuk GoShell: negosiasi opsi + echo per baris. Catat byte negosiasi ke log."""
import socket
import sys
import threading

PORT, LOG = int(sys.argv[1]), sys.argv[2]
IAC, DONT, DO, WONT, WILL, SB, SE = 255, 254, 253, 252, 251, 250, 240
ECHO, SGA, TTYPE, NAWS = 1, 3, 24, 31
NAMES = {DONT: 'DONT', DO: 'DO', WONT: 'WONT', WILL: 'WILL', ECHO: 'ECHO', SGA: 'SGA', TTYPE: 'TTYPE', NAWS: 'NAWS'}


def log(s):
    with open(LOG, 'a', encoding='utf-8') as f:
        f.write(s + '\n')


def handle(c):
    c.sendall(bytes([IAC, WILL, ECHO, IAC, WILL, SGA, IAC, DO, NAWS, IAC, DO, TTYPE]))
    c.sendall(b'\r\nRouter uji GoShell (Telnet)\r\nlogin: ')
    line, state, cmd, sb = b'', 0, 0, b''
    while True:
        data = c.recv(4096)
        if not data:
            break
        for b in data:
            if state == 0:
                if b == IAC:
                    state = 1
                elif b in (13,):
                    c.sendall(b'\r\nanda mengetik: ' + line + b'\r\n> ')
                    log('baris: ' + line.decode('utf-8', 'replace'))
                    line = b''
                elif b in (10, 0):
                    pass
                else:
                    line += bytes([b])
                    c.sendall(bytes([b]))  # server yang meng-echo (WILL ECHO)
            elif state == 1:
                if b in (DO, DONT, WILL, WONT):
                    cmd, state = b, 2
                elif b == SB:
                    sb, state = b'', 3
                else:
                    state = 0
            elif state == 2:
                log(f'klien: {NAMES.get(cmd, cmd)} {NAMES.get(b, b)}')
                if cmd == WILL and b == TTYPE:
                    c.sendall(bytes([IAC, SB, TTYPE, 1, IAC, SE]))
                state = 0
            elif state == 3:
                if b == IAC:
                    state = 4
                else:
                    sb += bytes([b])
            elif state == 4:
                if b == SE:
                    if sb[:1] == bytes([NAWS]):
                        log(f'NAWS {sb[1] * 256 + sb[2]}x{sb[3] * 256 + sb[4]}')
                    elif sb[:2] == bytes([TTYPE, 0]):
                        log('TTYPE ' + sb[2:].decode())
                    state = 0
                else:
                    sb += bytes([b])
                    state = 3
    c.close()


s = socket.socket()
s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
s.bind(('127.0.0.1', PORT))
s.listen()
while True:
    conn, _ = s.accept()
    threading.Thread(target=handle, args=(conn,), daemon=True).start()
