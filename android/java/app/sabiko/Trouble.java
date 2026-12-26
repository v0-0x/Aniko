package app.sabiko;

import android.text.TextUtils;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.atomic.AtomicReference;

/** Finds out why the program ended, as nobody at a TV can look into it. */
final class Trouble {
    private Trouble() {
    }

    static String of(Program program) {
        List<String> found = new ArrayList<>();
        String said = program.lastLines();
        found.add(said);
        Process process = program.process();
        Integer code = process == null ? null : Program.exitCode(process);
        if (code != null) {
            found.add("It ended with " + ending(code) + ".");
            if (said.isEmpty()) {
                found.add(systemLog());
                found.add(tryAlone(program));
            }
        }
        found.add(Device.describe());
        found.removeAll(java.util.Collections.singleton(""));
        return TextUtils.join("\n", found);
    }

    /** An exit code, or the signal that ended it: 128 is added to those. */
    private static String ending(int code) {
        switch (code) {
            case 128 + 4:
                return "SIGILL: it isn't made for this processor";
            case 128 + 6:
                return "SIGABRT";
            case 128 + 9:
                return "SIGKILL: Android ended it, maybe for its memory";
            case 128 + 11:
                return "SIGSEGV";
            case 128 + 31:
                return "SIGSYS: Android doesn't allow something it does";
            default:
                return "code " + code;
        }
    }

    /** What Android wrote about it, like a library that's missing. */
    private static String systemLog() {
        List<String> lines = new ArrayList<>();
        for (String line : run(new ProcessBuilder("logcat", "-d", "-v", "brief", "-t", "600")).split("\n")) {
            boolean isAbout = line.contains("libsabiko") || line.startsWith("F/");
            if (isAbout && !line.startsWith("I/" + Program.TAG)) lines.add(line);
        }
        return TextUtils.join("\n", lines.subList(Math.max(0, lines.size() - 8), lines.size()));
    }

    /** Whether it runs at all. */
    private static String tryAlone(Program program) {
        ProcessBuilder builder = new ProcessBuilder(program.file().getPath(), "--version");
        program.setUp(builder.environment());
        return "Asked for its version, it says: " + run(builder);
    }

    /** What a program writes within five seconds. */
    private static String run(ProcessBuilder builder) {
        Process process;
        try {
            process = builder.redirectErrorStream(true).start();
        } catch (IOException e) {
            return String.valueOf(e.getMessage());
        }
        AtomicReference<String> said = new AtomicReference<>("nothing");
        Thread reader = new Thread(() -> {
            StringBuilder text = new StringBuilder();
            try (BufferedReader lines = new BufferedReader(
                    new InputStreamReader(process.getInputStream(), StandardCharsets.UTF_8))) {
                for (String line = lines.readLine(); line != null; line = lines.readLine()) {
                    text.append(line).append('\n');
                }
            } catch (IOException e) {
                text.append(e.getMessage());
            }
            if (text.length() > 0) said.set(text.toString().trim());
        }, "trouble");
        reader.start();
        try {
            reader.join(5000);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
        process.destroy();
        return said.get();
    }
}
