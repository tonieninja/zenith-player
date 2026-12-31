#!/usr/bin/env python3
"""Udaje wolny kompozytor: przez podany czas nie oddaje dużych buforów. Użycie: wayland-hold.py GNIAZDO SEKUNDY."""
import os, select, socket, struct, sys, threading, time

name, hold = sys.argv[1], float(sys.argv[2])
run = os.environ['XDG_RUNTIME_DIR']


def pump(client):
    server = socket.socket(socket.AF_UNIX)
    server.connect(f"{run}/{os.environ['WAYLAND_DISPLAY']}")
    kinds, late, first = {1: 'display'}, [], None
    rest, spare = {client: b'', server: b''}, {client: [], server: []}

    def request(obj, op, body):
        nonlocal first
        u = lambda at: struct.unpack_from('<I', body, at)[0]
        kind = kinds.get(obj)
        if (kind, op) == ('display', 1):
            kinds[u(0)] = 'registry'
        elif (kind, op) == ('registry', 0):
            kinds[u(len(body) - 4)] = body[8 : 7 + u(4)].decode()
        elif (kind, op) == ('wl_shm', 0):
            kinds[u(0)] = 'pool'
        elif (kind, op) == ('pool', 0):
            big = u(8) * u(12) > 200_000
            kinds[u(0)] = 'buffer' if big else 'small'
            if big and first is None:
                first = time.monotonic()
                print(f'holding from the first {u(8)}x{u(12)} buffer', flush=True)
        elif (kind, op) in (('buffer', 0), ('small', 0), ('pool', 1)):
            kinds.pop(obj)
            late[:] = [m for m in late if m[:4] != struct.pack('<I', obj)]

    while True:
        left = None if first is None else first + hold - time.monotonic()
        if late and left <= 0:
            print(f'gave back {len(late)} buffers', flush=True)
            client.sendall(b''.join(late))
            late.clear()
        for src in select.select([client, server], [], [], max(left, 0) if late else None)[0]:
            dst = server if src is client else client
            data, fds, _, _ = socket.recv_fds(src, 65536, 28)
            if not data:
                return client.close(), server.close()
            buf, out = rest[src] + data, b''
            while len(buf) >= 8:
                obj, word = struct.unpack_from('<II', buf)
                size = word >> 16
                if len(buf) < size:
                    break
                msg, buf = buf[:size], buf[size:]
                if src is client:
                    request(obj, word & 0xFFFF, msg[8:])
                elif kinds.get(obj) == 'buffer' and time.monotonic() < first + hold:
                    late.append(msg)
                    continue
                out += msg
            rest[src] = buf
            spare[src] += fds
            if out:
                socket.send_fds(dst, [out], spare[src])
                for fd in spare[src]:
                    os.close(fd)
                spare[src] = []


door = socket.socket(socket.AF_UNIX)
door.bind(f'{run}/{name}')
door.listen()
print('ready', flush=True)
while True:
    threading.Thread(target=pump, args=(door.accept()[0],), daemon=True).start()
