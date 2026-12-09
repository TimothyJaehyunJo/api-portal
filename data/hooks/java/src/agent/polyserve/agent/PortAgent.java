package polyserve.agent;

import java.io.File;
import java.lang.instrument.Instrumentation;
import java.util.Map;
import java.util.Set;
import java.util.jar.JarFile;

public final class PortAgent {
    public static void premain(String agentArgs, Instrumentation inst) {
        try {
            // 1) Append ONLY the tiny PortHook boot jar to bootstrap so java.base classes can call it
            String bootJar = agentArgs;
            if (bootJar == null || bootJar.isBlank()) {
                File self = new File(PortAgent.class.getProtectionDomain().getCodeSource().getLocation().toURI());
                bootJar = new File(self.getParentFile(), "polyserve-port-hook-boot.jar").getAbsolutePath();
            }
            inst.appendToBootstrapClassLoaderSearch(new JarFile(bootJar));

            // 2) Let java.base read the bootstrap unnamed module (where polyserve.PortHook lives)
            Module javaBase = Object.class.getModule();
            Module hookModule = Class.forName("polyserve.PortHook", true, null).getModule();
            Module agentModule = PortAgent.class.getModule();
            inst.redefineModule(
                javaBase,
                Set.of(hookModule),
                Map.of("jdk.internal.org.objectweb.asm", Set.of(agentModule)),
                Map.of(),
                Set.of(),
                Map.of()
            );

            // 3) Install bytecode transformer for ServerSocket / ServerSocketChannelImpl bind()
            inst.addTransformer(new BindTransformer(), true);
            for (Class<?> cls : inst.getAllLoadedClasses()) {
                String n = cls.getName();
                if (("java.net.ServerSocket".equals(n) || "sun.nio.ch.ServerSocketChannelImpl".equals(n))
                        && inst.isModifiableClass(cls)) {
                    inst.retransformClasses(cls);
                }
            }
        } catch (Throwable t) {
            System.err.println("[PolyServe PortHook] Warning initializing Java port agent: " + t);
        }
    }
}
