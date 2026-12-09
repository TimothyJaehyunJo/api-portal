import com.sun.net.httpserver.HttpExchange;
import com.sun.net.httpserver.HttpServer;
import java.io.IOException;
import java.io.OutputStream;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.time.Instant;
import java.util.concurrent.Executors;

public class InventoryApi {
    public static void main(String[] args) throws IOException {
        String portEnv = System.getenv("PORT");
        int port = (portEnv != null && !portEnv.isBlank()) ? Integer.parseInt(portEnv) : 8080;

        HttpServer server = HttpServer.create(new InetSocketAddress("127.0.0.1", port), 0);
        server.setExecutor(Executors.newFixedThreadPool(8));

        server.createContext("/", exchange -> {
            String path = exchange.getRequestURI().getPath();
            if ("/".equals(path)) {
                String json = String.format(
                    "{\"service\":\"java-inventory-api\",\"language\":\"Java (%s)\",\"version\":\"1.0.0\",\"port\":%d,\"message\":\"Java 재고 관리 API v1이 정상 서빙 중입니다.\",\"endpoints\":[\"GET /\",\"GET /health\",\"GET /inventory\"]}",
                    System.getProperty("java.version"), port
                );
                sendJson(exchange, 200, json);
            } else {
                sendJson(exchange, 404, "{\"error\":\"Not Found\"}");
            }
        });

        server.createContext("/health", exchange -> {
            String json = String.format(
                "{\"status\":\"UP\",\"version\":\"1.0.0\",\"timestamp\":\"%s\"}",
                Instant.now().toString()
            );
            sendJson(exchange, 200, json);
        });

        server.createContext("/inventory", exchange -> {
            String json = "{\"version\":\"1.0.0\",\"warehouse\":\"Seoul-East\",\"items\":[{\"sku\":\"GPU-H100\",\"stock\":12},{\"sku\":\"NVME-4TB\",\"stock\":85}]}";
            sendJson(exchange, 200, json);
        });

        server.start();
        System.out.println("[Java v1] InventoryApi listening on 127.0.0.1:" + port);
    }

    private static void sendJson(HttpExchange exchange, int status, String json) throws IOException {
        byte[] bytes = json.getBytes(StandardCharsets.UTF_8);
        exchange.getResponseHeaders().set("Content-Type", "application/json; charset=utf-8");
        exchange.sendResponseHeaders(status, bytes.length);
        try (OutputStream os = exchange.getResponseBody()) {
            os.write(bytes);
        }
    }
}
