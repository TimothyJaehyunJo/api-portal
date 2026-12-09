package offline.util;

import java.time.Instant;

public class ResponseFormatter {
    public static String json(String service, String message) {
        return String.format(
            "{\"service\":\"%s\",\"mode\":\"offline-fat-jar\",\"message\":\"%s\",\"timestamp\":\"%s\"}",
            service, message, Instant.now().toString()
        );
    }
}
