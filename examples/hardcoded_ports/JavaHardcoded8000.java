import com.sun.net.httpserver.HttpServer;
import java.io.OutputStream;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;

// Java service with a HARDCODED port 8000 (already used on this host)
public class JavaHardcoded8000 {
    static final String VERSION = "1.0.0";

    public static void main(String[] args) throws Exception {
        HttpServer server = HttpServer.create(new InetSocketAddress("127.0.0.1", 8000), 0);
        server.createContext("/", ex -> {
            String path = ex.getRequestURI().getPath();
            String json = "/health".equals(path)
                ? "{\"status\":\"UP\",\"version\":\"" + VERSION + "\"}"
                : "{\"service\":\"hardcoded-java\",\"hardcoded_port\":8000,\"version\":\"" + VERSION + "\"}";
            byte[] b = json.getBytes(StandardCharsets.UTF_8);
            ex.getResponseHeaders().set("Content-Type", "application/json");
            ex.sendResponseHeaders(200, b.length);
            try (OutputStream os = ex.getResponseBody()) { os.write(b); }
        });
        server.start();
        System.out.println("listening (source says 8000), actual=" + server.getAddress().getPort());
    }
}
