package org.openxiii;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;

/**
 * Whether a folder is the original game, by the rule of the game itself (launcher.rs valid_game):
 * System/Engine.u, System/XIII.ini (or Default.ini before the first start) and the menu map
 * MapMenu.unr, in Maps or in a map folder of the ini's [Core.System] Paths (XIII+ moves the maps
 * to Maps/BaseSP and Maps/BaseMP). Every name is found in any case. No Android classes: the rule is
 * tested on its own.
 */
final class GameFolder {
    private GameFolder() {}

    static File child(File dir, String name) {
        File[] list = dir.listFiles();
        if (list == null) return null;
        for (File f : list) if (f.getName().equalsIgnoreCase(name)) return f;
        return null;
    }

    /**
     * The install's ini in its System folder: XIII.ini, or Default.ini in a never-started install
     * (XIII.exe creates XIII.ini from it on its first start, as OpenXIII does). Null without either.
     */
    static File iniOf(File sys) {
        File ini = child(sys, "XIII.ini");
        return ini != null ? ini : child(sys, "Default.ini");
    }

    /**
     * The folder of a search pattern of the ini ("..\Maps\BaseSP\*.unr") when it is a map folder,
     * relative to the System folder, each part found in any case ("." skipped, ".." the parent).
     * Null for another pattern or a folder that is not there.
     */
    static File mapFolder(File sys, String pattern) {
        String p = pattern.replace('\\', '/');
        int slash = p.lastIndexOf('/');
        String dir = slash < 0 ? "" : p.substring(0, slash);
        String file = p.substring(slash + 1);
        if (!file.equalsIgnoreCase("*.unr")) return null;
        File d = sys;
        for (String part : dir.split("/")) {
            if (part.isEmpty() || part.equals(".")) continue;
            d = part.equals("..") ? d.getAbsoluteFile().getParentFile() : child(d, part);
            if (d == null) return null;
        }
        return d;
    }

    /** The `Paths=` values of the [Core.System] section of the ini, in order. */
    static java.util.List<String> iniPaths(File ini) {
        java.util.List<String> out = new java.util.ArrayList<>();
        String text;
        try {
            text = new String(Files.readAllBytes(ini.toPath()), StandardCharsets.ISO_8859_1);
        } catch (IOException e) {
            return out;
        }
        boolean inSection = false;
        for (String line : text.split("\r?\n|\r")) {
            String t = line.trim();
            if (t.startsWith("[")) {
                inSection = t.equalsIgnoreCase("[Core.System]");
                continue;
            }
            int eq = t.indexOf('=');
            if (!inSection || eq < 0) continue;
            String value = t.substring(eq + 1).trim();
            if (t.substring(0, eq).trim().equalsIgnoreCase("Paths") && !value.isEmpty()) out.add(value);
        }
        return out;
    }

    /** The menu map MapMenu.unr: in Maps, else in the first map folder of the ini that has it. */
    static File mapMenu(File root) {
        File maps = child(root, "Maps");
        File menu = maps == null ? null : child(maps, "MapMenu.unr");
        if (menu != null && menu.isFile()) return menu;
        File sys = child(root, "System");
        File ini = sys == null ? null : iniOf(sys);
        if (ini == null) return null;
        for (String pattern : iniPaths(ini)) {
            File dir = mapFolder(sys, pattern);
            File found = dir == null ? null : child(dir, "MapMenu.unr");
            if (found != null && found.isFile()) return found;
        }
        return null;
    }

    static boolean isGame(File root) {
        File sys = child(root, "System");
        return sys != null && child(sys, "Engine.u") != null && iniOf(sys) != null && mapMenu(root) != null;
    }

    /** Why `chosen` is not the game: unreadable, or the files the game folder lacks ("" if none). */
    static String whatIsMissing(File chosen) {
        if (chosen.listFiles() == null) {
            return "This folder could not be read (allow access to files, or choose it from the device's storage).";
        }
        // The game folder meant: the one above when a System folder (or XIII.exe's) was chosen.
        File root = chosen;
        File parent = chosen.getParentFile();
        if (parent != null && (chosen.getName().equalsIgnoreCase("System") || child(chosen, "XIII.exe") != null)) root = parent;
        StringBuilder missing = new StringBuilder();
        File sys = child(root, "System");
        if (sys == null || child(sys, "Engine.u") == null) missing.append("\n- System/Engine.u");
        if (sys == null || iniOf(sys) == null) missing.append("\n- System/XIII.ini or System/Default.ini");
        if (mapMenu(root) == null) missing.append("\n- Maps/MapMenu.unr (or in the maps folder the game's ini names, as XIII+'s Maps/BaseSP)");
        return missing.length() == 0 ? "" : "Missing in " + root.getPath() + ":" + missing;
    }

    /** The game folder: the one chosen, its parent (System chosen) or one of its sub-folders. */
    static File findGame(File chosen) {
        if (isGame(chosen)) return chosen;
        File parent = chosen.getParentFile();
        if (parent != null && isGame(parent)) return parent;
        File[] list = chosen.listFiles();
        if (list != null) for (File f : list) if (f.isDirectory() && isGame(f)) return f;
        return null;
    }
}
