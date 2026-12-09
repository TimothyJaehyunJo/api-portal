import com.sun.net.httpserver.HttpServer;
import java.io.OutputStream;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;

public class InventoryApi {
    public static void main(String[] args) throws Exception {
        int port = Integer.parseInt(System.getenv().getOrDefault("PORT", "8080"));
        String pod = System.getenv().getOrDefault("POD_NAME", "pod-0");
        HttpServer server = HttpServer.create(new InetSocketAddress("127.0.0.1", port), 0);
        server.createContext("/", ex -> {
            String path = ex.getRequestURI().getPath();
            String json = "/health".equals(path)
                ? String.format("{\"status\":\"UP\",\"version\":\"1.0.0\",\"pod\":\"%s\"}", pod)
                : String.format("{\"service\":\"java-pod-inventory\",\"version\":\"1.0.0\",\"pod\":\"%s\",\"port\":%d}", pod, port);
            byte[] b = json.getBytes(StandardCharsets.UTF_8);
            ex.getResponseHeaders().set("Content-Type", "application/json; charset=utf-8");
            ex.sendResponseHeaders(200, b.length);
            try (OutputStream os = ex.getResponseBody()) { os.write(b); }
        });
        server.start();
        System.out.println("[" + pod + "] Java InventoryApi listening on " + port);
    }
}
