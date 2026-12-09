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
                    "{\"service\":\"java-inventory-api\",\"language\":\"Java (%s)\",\"version\":\"2.0.0-HOTSWAP\",\"port\":%d,\"message\":\"무중단 교체 성공! Java 재고 API v2가 실시간 컴파일 및 교체되었습니다.\",\"endpoints\":[\"GET /\",\"GET /health\",\"GET /inventory\"]}",
                    System.getProperty("java.version"), port
                );
                sendJson(exchange, 200, json);
            } else {
                sendJson(exchange, 404, "{\"error\":\"Not Found\"}");
            }
        });

        server.createContext("/health", exchange -> {
            String json = String.format(
                "{\"status\":\"UP\",\"version\":\"2.0.0-HOTSWAP\",\"timestamp\":\"%s\"}",
                Instant.now().toString()
            );
            sendJson(exchange, 200, json);
        });

        server.createContext("/inventory", exchange -> {
            String json = "{\"version\":\"2.0.0-HOTSWAP\",\"warehouse\":\"Seoul-East & Pangyo-DC\",\"items\":[{\"sku\":\"GPU-H100\",\"stock\":12},{\"sku\":\"GPU-B200\",\"stock\":8},{\"sku\":\"NVME-4TB\",\"stock\":120}]}";
            sendJson(exchange, 200, json);
        });

        server.start();
        System.out.println("[Java v2] InventoryApi listening on 127.0.0.1:" + port);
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
