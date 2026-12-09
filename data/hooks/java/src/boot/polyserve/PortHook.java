package polyserve;

import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.SocketAddress;
import java.util.concurrent.atomic.AtomicInteger;

public final class PortHook {
    private static final int TARGET_PORT;
    private static final AtomicInteger REMAPPED_SOURCE_PORT = new AtomicInteger(0);

    static {
        String raw = System.getenv("POLYSERVE_FORCE_PORT");
        if (raw == null || raw.isBlank()) {
            raw = System.getenv("PORT");
        }
        int parsed = 0;
        if (raw != null && !raw.isBlank()) {
            try {
                parsed = Integer.parseInt(raw.trim());
            } catch (NumberFormatException ignored) {
            }
        }
        TARGET_PORT = parsed;
    }

    private PortHook() {}

    public static SocketAddress remap(SocketAddress addr) {
        if (TARGET_PORT <= 0 || !(addr instanceof InetSocketAddress)) {
            return addr;
        }
        InetSocketAddress isa = (InetSocketAddress) addr;
        int origPort = isa.getPort();
        // Never touch ephemeral port 0
        if (origPort <= 0 || origPort == TARGET_PORT) {
            return addr;
        }
        if (REMAPPED_SOURCE_PORT.compareAndSet(0, origPort) || REMAPPED_SOURCE_PORT.get() == origPort) {
            System.out.println("[PolyServe PortHook] Redirected Java TCP bind port " + origPort + " -> " + TARGET_PORT);
            InetAddress host = isa.getAddress();
            return (host != null)
                ? new InetSocketAddress(host, TARGET_PORT)
                : new InetSocketAddress(TARGET_PORT);
        }
        return addr;
    }
}
