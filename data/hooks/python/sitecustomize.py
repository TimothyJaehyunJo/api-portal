import os
import socket
import sys

_TARGET_PORT_STR = os.environ.get("POLYSERVE_FORCE_PORT") or os.environ.get("PORT")
_TARGET_PORT = int(_TARGET_PORT_STR) if (_TARGET_PORT_STR and _TARGET_PORT_STR.isdigit()) else 0

if _TARGET_PORT > 0:
    _orig_socket_bind = socket.socket.bind
    _remapped_source_port = None

    def _polyserve_socket_bind(self, address):
        global _remapped_source_port
        try:
            is_tcp = (self.type & socket.SOCK_STREAM) == socket.SOCK_STREAM
            is_inet = self.family in (socket.AF_INET, getattr(socket, "AF_INET6", -1))
            if is_tcp and is_inet and isinstance(address, tuple) and len(address) >= 2:
                host, orig_port = address[0], address[1]
                # Never remap ephemeral port 0 (used by asyncio internal loopback socketpair)
                if isinstance(orig_port, int) and orig_port > 0 and orig_port != _TARGET_PORT:
                    if _remapped_source_port is None or _remapped_source_port == orig_port:
                        _remapped_source_port = orig_port
                        new_addr = (host, _TARGET_PORT) + address[2:]
                        sys.stderr.write(
                            f"[PolyServe PortHook] Redirected Python TCP bind port {orig_port} -> {_TARGET_PORT}\n"
                        )
                        sys.stderr.flush()
                        return _orig_socket_bind(self, new_addr)
        except Exception:
            pass
        return _orig_socket_bind(self, address)

    socket.socket.bind = _polyserve_socket_bind

    # Also normalize uvicorn.run / Flask.run if imported so reloaders don't spawn orphan watchers
    try:
        import uvicorn

        _orig_uvicorn_run = uvicorn.run

        def _patched_uvicorn_run(app, *args, **kwargs):
            orig_p = kwargs.get("port")
            if orig_p and orig_p != _TARGET_PORT:
                sys.stderr.write(
                    f"[PolyServe PortHook] Overriding uvicorn.run(port={orig_p}) -> port={_TARGET_PORT}\n"
                )
            kwargs["port"] = _TARGET_PORT
            kwargs["reload"] = False
            return _orig_uvicorn_run(app, *args, **kwargs)

        uvicorn.run = _patched_uvicorn_run
    except Exception:
        pass

    try:
        import flask

        _orig_flask_run = flask.Flask.run

        def _patched_flask_run(self, host=None, port=None, debug=None, load_dotenv=True, **options):
            if port and port != _TARGET_PORT:
                sys.stderr.write(
                    f"[PolyServe PortHook] Overriding Flask.run(port={port}) -> port={_TARGET_PORT}\n"
                )
            options["use_reloader"] = False
            return _orig_flask_run(self, host=host or "127.0.0.1", port=_TARGET_PORT, debug=debug, load_dotenv=load_dotenv, **options)

        flask.Flask.run = _patched_flask_run
    except Exception:
        pass
