/*
 * RustDB Workbench - Java JDBC bridge.
 *
 * Communicates with the Rust/CPUI frontend using newline-delimited JSON over
 * stdin/stdout. All diagnostic output goes to stderr so the protocol stream is
 * never corrupted. Requires Java 8 or newer; can be compiled to jdbc-bridge.jar
 * or launched directly with `java JdbcBridge.java` on Java 11+.
 */
package dev.jdbcworkbench.bridge;

import java.io.BufferedReader;
import java.io.File;
import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.PrintStream;
import java.math.BigDecimal;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.sql.Connection;
import java.sql.DatabaseMetaData;
import java.sql.PreparedStatement;
import java.sql.Driver;
import java.sql.DriverManager;
import java.sql.DriverPropertyInfo;
import java.sql.ResultSet;
import java.sql.ResultSetMetaData;
import java.sql.SQLException;
import java.sql.Statement;
import java.sql.Time;
import java.sql.Timestamp;
import java.sql.Types;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.Comparator;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Properties;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;
import java.util.jar.JarEntry;
import java.util.jar.JarFile;

public final class JdbcBridge {

    /** Must match `version` in Cargo.toml; `bridge_version_matches_crate` guards the pair. */
    private static final String BRIDGE_VERSION = "0.1.2";
    private static final PrintStream OUT = protocolOut();

    private static PrintStream protocolOut() {
        try {
            return new PrintStream(new FileOutputStream(FileDescriptor.out), true, "UTF-8");
        } catch (java.io.UnsupportedEncodingException e) {
            throw new AssertionError(e);
        }
    }

    private final Map<String, Session> sessions = new ConcurrentHashMap<String, Session>();
    private final ExecutorService networkTimeoutExecutor =
            Executors.newCachedThreadPool(new java.util.concurrent.ThreadFactory() {
                public Thread newThread(Runnable r) {
                    Thread t = new Thread(r, "jdbc-network-timeout");
                    t.setDaemon(true);
                    return t;
                }
            });

    public static void main(String[] args) throws Exception {
        // JDBC drivers occasionally print to System.out; keep stdout for JSON only.
        System.setOut(System.err);
        new JdbcBridge().serve();
    }

    /**
     * Serializes request execution on one worker thread while the reader thread stays free to
     * accept `cancel`, so a long-running statement no longer freezes every other command.
     */
    private final ExecutorService worker = Executors.newSingleThreadExecutor(
            new java.util.concurrent.ThreadFactory() {
                public Thread newThread(Runnable r) {
                    Thread t = new Thread(r, "jdbc-worker");
                    t.setDaemon(true);
                    return t;
                }
            });

    private void serve() throws Exception {
        BufferedReader in = new BufferedReader(
                new InputStreamReader(System.in, StandardCharsets.UTF_8));
        String line;
        while ((line = in.readLine()) != null) {
            line = line.trim();
            if (line.isEmpty()) {
                continue;
            }
            long id;
            String cmd;
            Map<String, Object> params;
            try {
                Map<String, Object> req = Json.asObject(Json.parse(line));
                id = Json.asLong(req.get("id"), -1);
                cmd = Json.asString(req.get("cmd"), "");
                params = Json.asObject(req.get("params"));
            } catch (Throwable t) {
                writeError(-1, t);
                continue;
            }
            if ("cancel".equals(cmd)) {
                // Runs on the reader thread; must never join the worker queue.
                try {
                    writeOk(id, cancelRequest(params));
                } catch (Throwable t) {
                    writeError(id, t);
                }
                continue;
            }
            final long requestId = id;
            final String requestCmd = cmd;
            final Map<String, Object> requestParams = params;
            worker.execute(new Runnable() {
                public void run() {
                    try {
                        writeOk(requestId, dispatch(requestCmd, requestParams));
                    } catch (Throwable t) {
                        writeError(requestId, t);
                    }
                }
            });
        }
        worker.shutdown();
        try {
            worker.awaitTermination(5, TimeUnit.SECONDS);
        } catch (InterruptedException ignored) {
            Thread.currentThread().interrupt();
        }
        for (Session s : sessions.values()) {
            s.close();
        }
        sessions.clear();
        closeDriverGroups();
        networkTimeoutExecutor.shutdownNow();
    }

    private static void writeOk(long id, Object data) {
        Map<String, Object> resp = new LinkedHashMap<String, Object>();
        resp.put("id", id);
        resp.put("ok", Boolean.TRUE);
        resp.put("data", data == null ? new LinkedHashMap<String, Object>() : data);
        OUT.println(Json.stringify(resp));
    }

    private static void writeError(long id, Throwable t) {
        Map<String, Object> resp = new LinkedHashMap<String, Object>();
        resp.put("id", id);
        resp.put("ok", Boolean.FALSE);
        resp.put("error", String.valueOf(t.getMessage() == null ? t.toString() : t.getMessage()));
        if (t instanceof SQLException) {
            SQLException se = (SQLException) t;
            resp.put("sqlState", String.valueOf(se.getSQLState()));
            resp.put("vendorCode", se.getErrorCode());
        }
        OUT.println(Json.stringify(resp));
        t.printStackTrace(System.err);
    }

    /** Interrupts the statement currently executing on the requested session, if any. */
    private Object cancelRequest(Map<String, Object> p) {
        Session s = sessions.get(Json.asString(p.get("session"), "default"));
        boolean cancelled = s != null && s.cancelRunning();
        Map<String, Object> r = new LinkedHashMap<String, Object>();
        r.put("cancelled", cancelled);
        return r;
    }

    private Object dispatch(String cmd, Map<String, Object> p) throws Exception {
        if ("info".equals(cmd)) {
            Map<String, Object> info = new LinkedHashMap<String, Object>();
            info.put("bridgeVersion", BRIDGE_VERSION);
            info.put("javaVersion", System.getProperty("java.version"));
            info.put("javaVendor", System.getProperty("java.vendor"));
            info.put("javaHome", System.getProperty("java.home"));
            info.put("osName", System.getProperty("os.name"));
            info.put("osArch", System.getProperty("os.arch"));
            info.put("drivers", allDrivers());
            return info;
        }
        if ("configure".equals(cmd)) {
            closeDriverGroups();
            Map<String, Object> groups = Json.asObject(p.get("driverGroups"));
            Map<String, Object> classes = Json.asObject(p.get("driverClasses"));
            for (Map.Entry<String, Object> e : groups.entrySet()) {
                String key = e.getKey() == null ? "" : e.getKey().trim();
                if (key.isEmpty()) continue;
                // A user-configured class is loaded explicitly, so jars without a
                // META-INF/services entry and non-preset driver classes still work.
                String configuredClass = Json.asString(classes.get(key), "");
                DriverRegistry reg = new DriverRegistry(key);
                reg.scan(Json.asStringList(e.getValue()), configuredClass);
                driverGroups.put(key, reg);
            }
            List<String> legacy = Json.asStringList(p.get("driverPaths"));
            if (!legacy.isEmpty() && !driverGroups.containsKey("__legacy__")) {
                DriverRegistry reg = new DriverRegistry("__legacy__");
                reg.scan(legacy, "");
                driverGroups.put("__legacy__", reg);
            }
            Map<String, Object> info = new LinkedHashMap<String, Object>();
            info.put("drivers", allDrivers());
            return info;
        }
        if ("connect".equals(cmd)) {
            String sessionId = Json.asString(p.get("session"), "default");
            String dbType = Json.asString(p.get("dbType"), "");
            String groupKey = dbType.isEmpty() ? "__legacy__" : dbType;
            DriverRegistry registry = driverGroups.get(groupKey);
            if (registry == null || registry.isEmpty()) {
                // Old global driver_paths live in "__legacy__" and remain usable
                // for any database type that has no explicit binding yet.
                DriverRegistry legacy = driverGroups.get("__legacy__");
                if (legacy != null && !legacy.isEmpty()) {
                    registry = legacy;
                }
            }
            if (registry == null || registry.isEmpty()) {
                throw new SQLException(dbType.isEmpty()
                        ? "尚未配置 JDBC 驱动 JAR，请在「设置 / JDBC 驱动管理」中选择数据库类型并添加 JAR"
                        : "数据库类型「" + dbType + "」未配置 JDBC 驱动 JAR，请在「设置 / JDBC 驱动管理」中添加");
            }
            Session old = sessions.remove(sessionId);
            if (old != null) {
                old.close();
            }
            Session session = new Session(registry, networkTimeoutExecutor);
            session.connect(p);
            sessions.put(sessionId, session);
            return session.summary();
        }
        Session s = requireSession(p);
        if ("disconnect".equals(cmd)) {
            String sessionId = Json.asString(p.get("session"), "default");
            s.close();
            // Remove by the request key: sessions are stored under the caller's session id,
            // never under `Session.id`, so reusing s.id would leak the closed entry.
            sessions.remove(sessionId);
            return Collections.emptyMap();
        }
        if ("ping".equals(cmd)) {
            long start = System.currentTimeMillis();
            boolean alive = s.isAlive((int) Json.asLong(p.get("timeout"), 5));
            Map<String, Object> r = new LinkedHashMap<String, Object>();
            r.put("alive", alive);
            r.put("elapsedMs", System.currentTimeMillis() - start);
            return r;
        }
        if ("set_auto_commit".equals(cmd)) {
            s.setAutoCommit(Json.asBool(p.get("autoCommit"), true));
            Map<String, Object> r = new LinkedHashMap<String, Object>();
            r.put("autoCommit", s.isAutoCommit());
            return r;
        }
        if ("commit".equals(cmd)) {
            s.commit();
            return Collections.emptyMap();
        }
        if ("rollback".equals(cmd)) {
            s.rollback();
            return Collections.emptyMap();
        }
        if ("catalogs".equals(cmd)) {
            return s.catalogs();
        }
        if ("schemas".equals(cmd)) {
            return s.schemas(Json.asString(p.get("catalog"), null));
        }
        if ("objects".equals(cmd)) {
            return s.objects(Json.asString(p.get("catalog"), null),
                    Json.asString(p.get("schema"), null),
                    Json.asStringList(p.get("types")));
        }
        if ("table_stats".equals(cmd)) {
            return s.tableStats(Json.asString(p.get("catalog"), null),
                    Json.asString(p.get("schema"), null));
        }
        if ("columns".equals(cmd)) {
            return s.columns(Json.asString(p.get("catalog"), null),
                    Json.asString(p.get("schema"), null),
                    Json.asString(p.get("table"), ""));
        }
        if ("indexes".equals(cmd)) {
            return s.indexes(Json.asString(p.get("catalog"), null),
                    Json.asString(p.get("schema"), null),
                    Json.asString(p.get("table"), ""));
        }
        if ("foreignKeys".equals(cmd)) {
            return s.foreignKeys(Json.asString(p.get("catalog"), null),
                    Json.asString(p.get("schema"), null),
                    Json.asString(p.get("table"), ""));
        }
        if ("triggers".equals(cmd)) {
            return s.triggers(Json.asString(p.get("catalog"), null),
                    Json.asString(p.get("schema"), null),
                    Json.asString(p.get("table"), null));
        }
        if ("ddl".equals(cmd)) {
            return s.ddl(Json.asString(p.get("catalog"), null),
                    Json.asString(p.get("schema"), null),
                    Json.asString(p.get("name"), ""),
                    Json.asString(p.get("type"), "TABLE"));
        }
        if ("open_table".equals(cmd)) {
            return s.openTable(p);
        }
        if ("export_sql".equals(cmd)) {
            return s.exportSql(p);
        }
        if ("export_csv".equals(cmd)) {
            return s.exportCsv(p);
        }
        if ("execute_file".equals(cmd)) {
            return s.executeFile(p);
        }
        if ("import_rows".equals(cmd)) {
            return s.importRows(p);
        }
        if ("query".equals(cmd)) {
            return s.executeSql(Json.asString(p.get("sql"), ""),
                    Json.asLong(p.get("maxRows"), 500),
                    Json.asLong(p.get("timeout"), 30),
                    (int) Json.asLong(p.get("fetchSize"), 200),
                    false, false, s.isReadOnly());
        }
        if ("execute".equals(cmd)) {
            return s.executeSql(Json.asString(p.get("sql"), ""),
                    Json.asLong(p.get("maxRows"), 500),
                    Json.asLong(p.get("timeout"), 30),
                    (int) Json.asLong(p.get("fetchSize"), 200),
                    true, Json.asBool(p.get("generatedKeys"), false), s.isReadOnly());
        }
        if ("explain".equals(cmd)) {
            return s.explain(Json.asString(p.get("sql"), ""),
                    Json.asLong(p.get("timeout"), 30));
        }
        throw new IllegalArgumentException("Unknown command: " + cmd);
    }

    private Session requireSession(Map<String, Object> p) {
        String id = Json.asString(p.get("session"), "default");
        Session s = sessions.get(id);
        if (s == null) {
            throw new IllegalStateException("Connection is not open: " + id);
        }
        return s;
    }

    /* ============================== JSON ============================== */

    static final class Json {
        private Json() {}

        static Map<String, Object> map() {
            return new LinkedHashMap<String, Object>();
        }

        static List<Object> list() {
            return new ArrayList<Object>();
        }

        static Object parse(String text) {
            Parser p = new Parser(text);
            Object v = p.value();
            p.ws();
            if (p.i != text.length()) {
                throw new IllegalArgumentException("Trailing JSON content at " + p.i);
            }
            return v;
        }

        static String stringify(Object v) {
            StringBuilder sb = new StringBuilder(256);
            write(v, sb);
            return sb.toString();
        }

        @SuppressWarnings("unchecked")
        static Map<String, Object> asObject(Object v) {
            if (v instanceof Map) {
                return (Map<String, Object>) v;
            }
            return map();
        }

        @SuppressWarnings("unchecked")
        static List<Object> asArray(Object v) {
            if (v instanceof List) {
                return (List<Object>) v;
            }
            return Collections.emptyList();
        }

        static String asString(Object v, String fallback) {
            if (v == null) {
                return fallback;
            }
            if (v instanceof String) {
                return (String) v;
            }
            return String.valueOf(v);
        }

        static long asLong(Object v, long fallback) {
            if (v instanceof Number) {
                return ((Number) v).longValue();
            }
            if (v instanceof String) {
                try {
                    return Long.parseLong((String) v);
                } catch (NumberFormatException ignored) {
                    return fallback;
                }
            }
            return fallback;
        }

        static boolean asBool(Object v, boolean fallback) {
            if (v instanceof Boolean) {
                return ((Boolean) v).booleanValue();
            }
            return fallback;
        }

        static List<String> asStringList(Object v) {
            List<String> out = new ArrayList<String>();
            for (Object item : asArray(v)) {
                if (item != null) {
                    out.add(String.valueOf(item));
                }
            }
            return out;
        }

        private static void write(Object v, StringBuilder sb) {
            if (v == null) {
                sb.append("null");
            } else if (v instanceof String) {
                quote((String) v, sb);
            } else if (v instanceof Boolean || v instanceof Number) {
                sb.append(v);
            } else if (v instanceof Map) {
                sb.append('{');
                boolean first = true;
                for (Map.Entry<?, ?> e : ((Map<?, ?>) v).entrySet()) {
                    if (!first) sb.append(',');
                    first = false;
                    quote(String.valueOf(e.getKey()), sb);
                    sb.append(':');
                    write(e.getValue(), sb);
                }
                sb.append('}');
            } else if (v instanceof Iterable) {
                sb.append('[');
                boolean first = true;
                for (Object item : (Iterable<?>) v) {
                    if (!first) sb.append(',');
                    first = false;
                    write(item, sb);
                }
                sb.append(']');
            } else {
                quote(String.valueOf(v), sb);
            }
        }

        private static void quote(String s, StringBuilder sb) {
            sb.append('"');
            for (int i = 0; i < s.length(); i++) {
                char c = s.charAt(i);
                switch (c) {
                    case '"': sb.append("\\\""); break;
                    case '\\': sb.append("\\\\"); break;
                    case '\n': sb.append("\\n"); break;
                    case '\r': sb.append("\\r"); break;
                    case '\t': sb.append("\\t"); break;
                    case '\b': sb.append("\\b"); break;
                    case '\f': sb.append("\\f"); break;
                    default:
                        if (c < 0x20) {
                            sb.append(String.format(Locale.ROOT, "\\u%04x", (int) c));
                        } else {
                            sb.append(c);
                        }
                }
            }
            sb.append('"');
        }

        private static final class Parser {
            final String s;
            int i = 0;

            Parser(String s) { this.s = s; }

            void ws() {
                while (i < s.length() && Character.isWhitespace(s.charAt(i))) i++;
            }

            Object value() {
                ws();
                if (i >= s.length()) throw new IllegalArgumentException("Unexpected EOF in JSON");
                char c = s.charAt(i);
                if (c == '{') return object();
                if (c == '[') return array();
                if (c == '"') return string();
                if (c == 't') return literal("true", Boolean.TRUE);
                if (c == 'f') return literal("false", Boolean.FALSE);
                if (c == 'n') return literal("null", null);
                return number();
            }

            Object literal(String word, Object val) {
                if (!s.startsWith(word, i)) {
                    throw new IllegalArgumentException("Invalid literal at " + i);
                }
                i += word.length();
                return val;
            }

            Map<String, Object> object() {
                i++; // {
                Map<String, Object> m = map();
                ws();
                if (i < s.length() && s.charAt(i) == '}') { i++; return m; }
                while (true) {
                    ws();
                    String key = string();
                    ws();
                    expect(':');
                    m.put(key, value());
                    ws();
                    char c = next();
                    if (c == '}') return m;
                    if (c != ',') throw new IllegalArgumentException("Expected ',' or '}' at " + i);
                }
            }

            List<Object> array() {
                i++; // [
                List<Object> l = list();
                ws();
                if (i < s.length() && s.charAt(i) == ']') { i++; return l; }
                while (true) {
                    l.add(value());
                    ws();
                    char c = next();
                    if (c == ']') return l;
                    if (c != ',') throw new IllegalArgumentException("Expected ',' or ']' at " + i);
                }
            }

            String string() {
                expect('"');
                StringBuilder sb = new StringBuilder();
                while (i < s.length()) {
                    char c = s.charAt(i++);
                    if (c == '"') return sb.toString();
                    if (c != '\\') { sb.append(c); continue; }
                    char e = s.charAt(i++);
                    switch (e) {
                        case '"': sb.append('"'); break;
                        case '\\': sb.append('\\'); break;
                        case '/': sb.append('/'); break;
                        case 'b': sb.append('\b'); break;
                        case 'f': sb.append('\f'); break;
                        case 'n': sb.append('\n'); break;
                        case 'r': sb.append('\r'); break;
                        case 't': sb.append('\t'); break;
                        case 'u':
                            sb.append((char) Integer.parseInt(s.substring(i, i + 4), 16));
                            i += 4;
                            break;
                        default: throw new IllegalArgumentException("Bad escape at " + i);
                    }
                }
                throw new IllegalArgumentException("Unterminated string");
            }

            Number number() {
                int start = i;
                boolean floating = false;
                if (i < s.length() && s.charAt(i) == '-') i++;
                while (i < s.length()) {
                    char c = s.charAt(i);
                    if (c >= '0' && c <= '9') { i++; continue; }
                    if (c == '.' || c == 'e' || c == 'E' || c == '+' || c == '-') {
                        floating = floating || c == '.' || c == 'e' || c == 'E';
                        i++;
                        continue;
                    }
                    break;
                }
                String token = s.substring(start, i);
                if (token.isEmpty()) throw new IllegalArgumentException("Expected number at " + start);
                try {
                    return floating ? (Number) Double.valueOf(token) : (Number) Long.valueOf(token);
                } catch (NumberFormatException ex) {
                    throw new IllegalArgumentException("Invalid number: " + token, ex);
                }
            }

            char next() {
                if (i >= s.length()) throw new IllegalArgumentException("Unexpected EOF");
                return s.charAt(i++);
            }

            void expect(char c) {
                if (next() != c) throw new IllegalArgumentException("Expected '" + c + "' at " + i);
            }
        }
    }

    /* ======================= JDBC DRIVER REGISTRY ======================= */

    static final class DriverEntry {
        final String group;
        final String jar;
        final String className;
        final Driver driver;

        DriverEntry(String group, String jar, String className, Driver driver) {
            this.group = group;
            this.jar = jar;
            this.className = className;
            this.driver = driver;
        }

        Map<String, Object> info() {
            Map<String, Object> m = Json.map();
            m.put("group", group);
            m.put("jar", jar);
            m.put("className", className);
            m.put("name", driver.getClass().getSimpleName());
            m.put("jdbcMajor", driver.getMajorVersion());
            m.put("jdbcMinor", driver.getMinorVersion());
            m.put("jdbcCompliant", driver.jdbcCompliant());
            m.put("urlTemplate", Preset.urlTemplate(className));
            return m;
        }
    }

    static final class Preset {
        final String driverClass;
        final String label;
        final String urlTemplate;
        final String defaultPort;

        Preset(String driverClass, String label, String urlTemplate, String defaultPort) {
            this.driverClass = driverClass;
            this.label = label;
            this.urlTemplate = urlTemplate;
            this.defaultPort = defaultPort;
        }

        static final List<Preset> ALL = Arrays.asList(
                new Preset("com.mysql.cj.jdbc.Driver", "MySQL 8+",
                        "jdbc:mysql://{host}:{port}/{database}?useUnicode=true&characterEncoding=utf8&serverTimezone=Asia/Shanghai", "3306"),
                new Preset("com.mysql.jdbc.Driver", "MySQL 5.x",
                        "jdbc:mysql://{host}:{port}/{database}?useUnicode=true&characterEncoding=utf8", "3306"),
                new Preset("org.postgresql.Driver", "PostgreSQL",
                        "jdbc:postgresql://{host}:{port}/{database}", "5432"),
                new Preset("org.opengauss.Driver", "openGauss",
                        "jdbc:opengauss://{host}:{port}/{database}", "5432"),
                new Preset("com.huawei.gaussdb.jdbc.Driver", "GaussDB",
                        "jdbc:gaussdb://{host}:{port}/{database}", "8000"),
                new Preset("oracle.jdbc.OracleDriver", "Oracle",
                        "jdbc:oracle:thin:@{host}:{port}:{database}", "1521"),
                new Preset("com.microsoft.sqlserver.jdbc.SQLServerDriver", "SQL Server",
                        "jdbc:sqlserver://{host}:{port};databaseName={database};encrypt=false", "1433"),
                new Preset("dm.jdbc.driver.DmDriver", "达梦 Dameng",
                        "jdbc:dm://{host}:{port}/{database}", "5236"),
                new Preset("com.kingbase8.Driver", "人大金仓 KingbaseES",
                        "jdbc:kingbase8://{host}:{port}/{database}", "54321"),
                new Preset("com.kingbase.Driver", "人大金仓 KingbaseES (旧)",
                        "jdbc:kingbase://{host}:{port}/{database}", "54321"),
                new Preset("com.neusoft.solid.driver.Driver", "神通 Oscar",
                        "jdbc:oscar://{host}:{port}/{database}", "2003"),
                new Preset("com.gbase.jdbc.Driver", "南大通用 GBase 8s",
                        "jdbc:gbasedbt-sqli://{host}:{port}/{database}", "9088"),
                new Preset("org.mariadb.jdbc.Driver", "MariaDB",
                        "jdbc:mariadb://{host}:{port}/{database}", "3306"),
                new Preset("com.clickhouse.jdbc.ClickHouseDriver", "ClickHouse",
                        "jdbc:ch://{host}:{port}/{database}", "8123"),
                new Preset("com.alibaba.oceanbase.jdbc.Driver", "OceanBase",
                        "jdbc:oceanbase://{host}:{port}/{database}", "2883"),
                new Preset("com.ibm.db2.jcc.DB2Driver", "DB2",
                        "jdbc:db2://{host}:{port}/{database}", "50000"),
                new Preset("org.h2.Driver", "H2",
                        "jdbc:h2:tcp://{host}:{port}/{database}", "9092"),
                new Preset("org.sqlite.JDBC", "SQLite",
                        "jdbc:sqlite:{database}", "")
        );

        static String urlTemplate(String className) {
            for (Preset p : ALL) {
                if (p.driverClass.equals(className)) return p.urlTemplate;
            }
            return "";
        }
    }

    static final class DriverRegistry {
        private final String group;
        private URLClassLoader loader;
        private String configuredClass = "";
        private final List<DriverEntry> entries = new ArrayList<DriverEntry>();

        DriverRegistry(String group) {
            this.group = group;
        }

        boolean isEmpty() {
            return entries.isEmpty();
        }

        /**
         * Loads every jar under `paths` and, when `configuredClass` is set, explicitly loads that
         * driver class even if the jar has no service descriptor and no built-in preset matches.
         */
        void scan(List<String> paths, String configuredClass) {
            this.configuredClass = configuredClass == null ? "" : configuredClass.trim();
            List<URL> urls = new ArrayList<URL>();
            List<File> jars = new ArrayList<File>();
            for (String raw : paths) {
                if (raw == null || raw.trim().isEmpty()) continue;
                collectJars(new File(raw.trim()), jars, 0);
            }
            for (File jar : jars) {
                try {
                    urls.add(jar.toURI().toURL());
                } catch (Exception ignored) {
                    // Unreadable path: skip.
                }
            }
            if (urls.isEmpty()) return;
            loader = URLClassLoader.newInstance(
                    urls.toArray(new URL[0]), JdbcBridge.class.getClassLoader());
            Thread.currentThread().setContextClassLoader(loader);
            for (File jar : jars) {
                loadFromJar(jar);
            }
            if (!this.configuredClass.isEmpty() && findEntry(this.configuredClass) == null) {
                loadConfiguredClass(this.configuredClass);
            }
        }

        private DriverEntry findEntry(String className) {
            for (DriverEntry e : entries) {
                if (e.className.equals(className)) return e;
            }
            return null;
        }

        private void loadConfiguredClass(String className) {
            try {
                Class<?> cls = Class.forName(className, true, loader);
                Driver driver = (Driver) cls.getDeclaredConstructor().newInstance();
                entries.add(new DriverEntry(group, sourceOf(cls), className, driver));
            } catch (Throwable t) {
                System.err.println("[driver] configured class " + className
                        + " cannot be loaded: " + t.getMessage());
            }
        }

        /** Absolute path of the jar that supplied `cls`, for the driver list in Settings. */
        private static String sourceOf(Class<?> cls) {
            try {
                java.security.CodeSource cs = cls.getProtectionDomain().getCodeSource();
                if (cs != null && cs.getLocation() != null) {
                    return new File(cs.getLocation().toURI()).getAbsolutePath();
                }
            } catch (Throwable ignored) {
                // Unsigned/unusual class loaders have no code source.
            }
            return "";
        }

        private static void collectJars(File f, List<File> out, int depth) {
            if (!f.exists() || depth > 3) return;
            if (f.isFile()) {
                if (f.getName().toLowerCase(Locale.ROOT).endsWith(".jar")) out.add(f);
                return;
            }
            File[] children = f.listFiles();
            if (children == null) return;
            Arrays.sort(children, new Comparator<File>() {
                public int compare(File a, File b) { return a.getName().compareTo(b.getName()); }
            });
            for (File child : children) {
                if (child.isDirectory()) {
                    collectJars(child, out, depth + 1);
                } else if (child.getName().toLowerCase(Locale.ROOT).endsWith(".jar")) {
                    out.add(child);
                }
            }
        }

        private void loadFromJar(File jar) {
            JarFile jf = null;
            try {
                jf = new JarFile(jar);
                Set<String> candidates = new LinkedHashSet<String>();
                JarEntry services = jf.getJarEntry("META-INF/services/java.sql.Driver");
                if (services != null) {
                    BufferedReader r = new BufferedReader(new InputStreamReader(
                            jf.getInputStream(services), StandardCharsets.UTF_8));
                    String line;
                    while ((line = r.readLine()) != null) {
                        line = line.trim();
                        if (!line.isEmpty() && !line.startsWith("#")) {
                            candidates.add(line);
                        }
                    }
                    r.close();
                }
                for (Preset preset : Preset.ALL) {
                    if (jf.getJarEntry(preset.driverClass.replace('.', '/') + ".class") != null) {
                        candidates.add(preset.driverClass);
                    }
                }
                for (String className : candidates) {
                    try {
                        Class<?> cls = Class.forName(className, true, loader);
                        Driver driver = (Driver) cls.getDeclaredConstructor().newInstance();
                        entries.add(new DriverEntry(group, jar.getAbsolutePath(), className, driver));
                    } catch (Throwable t) {
                        System.err.println("[driver] skip " + className + " in " + jar.getName()
                                + ": " + t.getMessage());
                    }
                }
            } catch (Exception e) {
                System.err.println("[driver] cannot read " + jar + ": " + e.getMessage());
            } finally {
                if (jf != null) {
                    try { jf.close(); } catch (IOException ignored) {}
                }
            }
        }

        Driver find(String className, String url) throws SQLException {
            for (DriverEntry e : entries) {
                if (className != null && !className.isEmpty()) {
                    if (e.className.equals(className)) return e.driver;
                } else if (e.driver.acceptsURL(url)) {
                    return e.driver;
                }
            }
            if (className != null && !className.isEmpty()) {
                try {
                    Class<?> cls = Class.forName(className, true, loader);
                    return (Driver) cls.getDeclaredConstructor().newInstance();
                } catch (Exception ex) {
                    throw new SQLException("JDBC driver class not found: " + className
                            + " (check JDBC driver path in Settings)", ex);
                }
            }
            throw new SQLException("No JDBC driver accepts URL: " + url
                    + " (check JDBC driver path in Settings)");
        }

        List<Map<String, Object>> list() {
            List<Map<String, Object>> out = new ArrayList<Map<String, Object>>();
            for (DriverEntry e : entries) out.add(e.info());
            return out;
        }

        String group() {
            return group;
        }

        void close() {
            if (loader != null) {
                try { loader.close(); } catch (IOException ignored) {}
                loader = null;
            }
            entries.clear();
        }
    }

    private final Map<String, DriverRegistry> driverGroups =
            new LinkedHashMap<String, DriverRegistry>();

    private void closeDriverGroups() {
        for (DriverRegistry reg : driverGroups.values()) {
            reg.close();
        }
        driverGroups.clear();
    }

    private List<Map<String, Object>> allDrivers() {
        List<Map<String, Object>> out = new ArrayList<Map<String, Object>>();
        for (DriverRegistry reg : driverGroups.values()) {
            out.addAll(reg.list());
        }
        return out;
    }

    /* ============================== SESSION ============================== */

    static final class Session {
        final String id;
        final DriverRegistry registry;
        final ExecutorService timeoutExecutor;
        Connection conn;
        boolean readOnly;
        String url;
        /** Lower-cased `DatabaseMetaData.getDatabaseProductName()`; drives dialect choices. */
        String product = "";
        int majorVersion = 0;
        /** Statement currently executing, so `cancel` can interrupt it from another thread. */
        volatile Statement running;

        Session(DriverRegistry registry, ExecutorService timeoutExecutor) {
            this.id = "session";
            this.registry = registry;
            this.timeoutExecutor = timeoutExecutor;
        }

        void connect(Map<String, Object> p) throws SQLException {
            url = Json.asString(p.get("url"), "");
            String driverClass = Json.asString(p.get("driver"), null);
            readOnly = Json.asBool(p.get("readOnly"), false);
            if (url.isEmpty()) throw new SQLException("JDBC URL is empty");
            Driver driver = registry.find(driverClass, url);
            Properties props = new Properties();
            Map<String, Object> extra = Json.asObject(p.get("properties"));
            for (Map.Entry<String, Object> e : extra.entrySet()) {
                if (e.getValue() != null) props.setProperty(e.getKey(), String.valueOf(e.getValue()));
            }
            String user = Json.asString(p.get("user"), null);
            String password = Json.asString(p.get("password"), null);
            if (user != null && !user.isEmpty()) props.setProperty("user", user);
            if (password != null) props.setProperty("password", password);
            long loginTimeout = Json.asLong(p.get("loginTimeout"), 10);
            if (!props.containsKey("connectTimeout") && loginTimeout > 0) {
                props.setProperty("connectTimeout", String.valueOf(loginTimeout * 1000));
            }
            if (loginTimeout > 0) {
                // `connectTimeout` above is a MySQL property; DriverManager covers the
                // drivers that honour the JDBC-wide login timeout (Oracle, SQL Server, ...).
                try {
                    DriverManager.setLoginTimeout((int) Math.min(loginTimeout, 600));
                } catch (Throwable ignored) {
                    // Security manager or unsupported runtime.
                }
            }
            conn = driver.connect(url, props);
            if (conn == null) {
                throw new SQLException("Driver " + driver.getClass().getName()
                        + " returned null connection for " + url);
            }
            conn.setReadOnly(readOnly);
            conn.setAutoCommit(true);
            try {
                DatabaseMetaData md = conn.getMetaData();
                String name = md.getDatabaseProductName();
                product = name == null ? "" : name.toLowerCase(Locale.ROOT);
                majorVersion = md.getDatabaseMajorVersion();
            } catch (Throwable ignored) {
                // Dialect detection is best effort.
            }
            int networkTimeout = (int) (Json.asLong(p.get("timeout"), 30) * 1000);
            if (networkTimeout > 0) {
                try {
                    conn.setNetworkTimeout(timeoutExecutor, networkTimeout);
                } catch (Throwable ignored) {
                    // Some embedded drivers do not support network timeouts.
                }
            }
        }

        boolean cancelRunning() {
            Statement st = running;
            if (st == null) {
                return false;
            }
            try {
                st.cancel();
                return true;
            } catch (Throwable t) {
                return false;
            }
        }

        boolean isReadOnly() { return readOnly; }

        private void requireOpen() throws SQLException {
            if (conn == null || conn.isClosed()) {
                throw new SQLException("Connection is not open");
            }
        }

        void setAutoCommit(boolean value) throws SQLException {
            requireOpen();
            if (value == conn.getAutoCommit()) return;
            // Flush any pending work before switching modes so no statement is silently lost.
            if (!value) conn.commit();
            conn.setAutoCommit(value);
        }

        boolean isAutoCommit() throws SQLException {
            requireOpen();
            return conn.getAutoCommit();
        }

        void commit() throws SQLException {
            requireOpen();
            if (conn.getAutoCommit()) {
                throw new SQLException("当前为自动提交模式，无需提交");
            }
            conn.commit();
        }

        void rollback() throws SQLException {
            requireOpen();
            if (conn.getAutoCommit()) {
                throw new SQLException("当前为自动提交模式，无需回滚");
            }
            conn.rollback();
        }

        Map<String, Object> summary() throws SQLException {
            DatabaseMetaData md = conn.getMetaData();
            Map<String, Object> m = Json.map();
            m.put("url", url);
            m.put("catalog", conn.getCatalog());
            m.put("schema", safe(() -> conn.getSchema()));
            m.put("autoCommit", conn.getAutoCommit());
            m.put("readOnly", conn.isReadOnly());
            m.put("driverName", md.getDriverName());
            m.put("driverVersion", md.getDriverVersion());
            m.put("dbProduct", md.getDatabaseProductName());
            m.put("dbVersion", md.getDatabaseProductVersion());
            m.put("identifierQuote", safe(md::getIdentifierQuoteString));
            m.put("supportsTransactions", safe(md::supportsTransactions));
            return m;
        }

        boolean isAlive(int timeoutSeconds) {
            try {
                return conn != null && !conn.isClosed() && conn.isValid(timeoutSeconds);
            } catch (Throwable e) {
                return false;
            }
        }

        void close() {
            if (conn != null) {
                try { conn.close(); } catch (Throwable ignored) {}
                conn = null;
            }
        }

        List<String> catalogs() throws SQLException {
            List<String> out = new ArrayList<String>();
            ResultSet rs = conn.getMetaData().getCatalogs();
            try {
                while (rs.next()) {
                    String c = rs.getString("TABLE_CAT");
                    if (c != null) out.add(c);
                }
            } finally {
                rs.close();
            }
            return out;
        }

        List<String> schemas(String catalog) throws SQLException {
            List<String> out = new ArrayList<String>();
            ResultSet rs = conn.getMetaData().getSchemas(catalog, null);
            try {
                while (rs.next()) {
                    String s = rs.getString("TABLE_SCHEM");
                    if (s != null) out.add(s);
                }
            } finally {
                rs.close();
            }
            return out;
        }

        List<Map<String, Object>> objects(String catalog, String schema, List<String> types)
                throws SQLException {
            String[] wanted = types == null || types.isEmpty()
                    ? new String[] { "TABLE", "VIEW" }
                    : types.toArray(new String[0]);
            List<Map<String, Object>> out = new ArrayList<Map<String, Object>>();
            DatabaseMetaData md = conn.getMetaData();
            addTables(out, md, catalog, schema, wanted);
            if (contains(wanted, "PROCEDURE")) addRoutines(out, md, catalog, schema, false);
            if (contains(wanted, "FUNCTION")) addRoutines(out, md, catalog, schema, true);
            Collections.sort(out, new Comparator<Map<String, Object>>() {
                public int compare(Map<String, Object> a, Map<String, Object> b) {
                    return Json.asString(a.get("name"), "").compareToIgnoreCase(
                            Json.asString(b.get("name"), ""));
                }
            });
            return out;
        }

        /**
         * Lists tables and views in a catalog/schema with best-effort metadata estimates for
         * row count, size and comment. Estimates are intentionally cheap (no COUNT(*) scans)
         * and may be stale; unsupported dialects simply leave rows/size unset.
         */
        Map<String, Object> tableStats(String catalog, String schema) throws SQLException {
            List<Map<String, Object>> out = new ArrayList<Map<String, Object>>();
            Map<String, Map<String, Object>> byName = new HashMap<String, Map<String, Object>>();
            ResultSet rs = conn.getMetaData().getTables(catalog, schema, "%",
                    new String[] { "TABLE", "VIEW", "SYSTEM TABLE", "SYSTEM VIEW" });
            try {
                while (rs.next()) {
                    String name = nvl(rs.getString("TABLE_NAME"));
                    Map<String, Object> m = Json.map();
                    m.put("name", name);
                    m.put("type", nvl(rs.getString("TABLE_TYPE")));
                    m.put("rows", null);
                    m.put("size", null);
                    m.put("remark", nvl(rs.getString("REMARKS")));
                    out.add(m);
                    byName.put(name.toUpperCase(Locale.ROOT), m);
                }
            } finally {
                rs.close();
            }
            String estimateError = null;
            try {
                estimateError = enrichTableStats(byName, catalog, schema);
            } catch (Throwable t) {
                // Metadata estimates are optional; never fail the listing because of them.
                estimateError = t.getMessage() == null
                        ? t.getClass().getSimpleName() : t.getMessage();
            }
            Collections.sort(out, new Comparator<Map<String, Object>>() {
                public int compare(Map<String, Object> a, Map<String, Object> b) {
                    return Json.asString(a.get("name"), "").compareToIgnoreCase(
                            Json.asString(b.get("name"), ""));
                }
            });
            Map<String, Object> result = Json.map();
            result.put("items", out);
            result.put("estimateError", estimateError);
            return result;
        }

        private String enrichTableStats(Map<String, Map<String, Object>> byName,
                                        String catalog, String schema) throws SQLException {
            String sql = statsQuery(catalog, schema);
            if (sql == null || byName.isEmpty()) return null;
            Statement st = conn.createStatement();
            try {
                st.setQueryTimeout(10);
                ResultSet rs = st.executeQuery(sql);
                try {
                    while (rs.next()) {
                        String name = nvl(rs.getString(1));
                        Map<String, Object> m = byName.get(name.toUpperCase(Locale.ROOT));
                        if (m == null) continue;
                        String type = nvl((String) m.get("type")).toUpperCase(Locale.ROOT);
                        // Views have no meaningful row/size estimate on most engines
                        // (H2, for example, reports a placeholder 100 rows).
                        if (type.contains("VIEW")) continue;
                        Object rows = rs.getObject(2);
                        Object size = rs.getObject(3);
                        String remark = rs.getString(4);
                        if (rows instanceof Number) {
                            long r = ((Number) rows).longValue();
                            // PostgreSQL-family reltuples is -1 when ANALYZE has not run.
                            if (r >= 0) m.put("rows", r);
                        }
                        if (size instanceof Number) m.put("size", ((Number) size).longValue());
                        if (remark != null && !remark.trim().isEmpty()
                                && nvl((String) m.get("remark")).isEmpty()) {
                            m.put("remark", remark.trim());
                        }
                    }
                } finally {
                    rs.close();
                }
            } finally {
                st.close();
            }
            return null;
        }

        /** Returns a dialect-specific metadata query: name, rows, bytes, comment. */
        private String statsQuery(String catalog, String schema) {
            if (product.contains("mysql") || product.contains("mariadb")) {
                String db = catalog != null && !catalog.isEmpty() ? catalog : schema;
                if (db == null || db.isEmpty()) return null;
                return "SELECT TABLE_NAME, TABLE_ROWS, "
                        + "COALESCE(DATA_LENGTH, 0) + COALESCE(INDEX_LENGTH, 0), TABLE_COMMENT "
                        + "FROM information_schema.TABLES WHERE TABLE_SCHEMA = " + quoteLiteral(db);
            }
            if (product.contains("postgres") || product.contains("opengauss")
                    || product.contains("gaussdb") || product.contains("kingbase")
                    || product.contains("greenplum")) {
                // A Catalog node has no schema; fall back to the connection's current schema
                // (usually public) instead of skipping the estimates entirely.
                String sch = schema != null && !schema.isEmpty()
                        ? quoteLiteral(schema) : "current_schema()";
                return "SELECT c.relname, c.reltuples::bigint, "
                        + "CASE WHEN c.relkind IN ('v', 'm', 'f') THEN NULL "
                        + "ELSE pg_total_relation_size(c.oid) END, "
                        + "obj_description(c.oid, 'pg_class') "
                        + "FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace "
                        + "WHERE n.nspname = " + sch
                        + " AND c.relkind IN ('r', 'p', 'v', 'm', 'f')";
            }
            if (product.contains("oracle") || product.contains("dameng")) {
                String owner = schema != null && !schema.isEmpty() ? schema : catalog;
                if (owner == null || owner.isEmpty()) return null;
                return "SELECT t.TABLE_NAME, t.NUM_ROWS, t.BLOCKS * 8192, c.COMMENTS "
                        + "FROM ALL_TABLES t LEFT JOIN ALL_TAB_COMMENTS c "
                        + "ON c.OWNER = t.OWNER AND c.TABLE_NAME = t.TABLE_NAME "
                        + "WHERE t.OWNER = " + quoteLiteral(owner);
            }
            if (product.contains("microsoft") || product.contains("sql server")
                    || product.contains("sqlserver")) {
                String sch = schema != null && !schema.isEmpty() ? schema : "dbo";
                return "SELECT t.name, "
                        + "SUM(CASE WHEN ps.index_id IN (0, 1) THEN ps.row_count ELSE 0 END), "
                        + "SUM(ps.reserved_page_count) * 8192, "
                        + "CAST(ep.value AS NVARCHAR(4000)) "
                        + "FROM sys.tables t JOIN sys.schemas s ON s.schema_id = t.schema_id "
                        + "LEFT JOIN sys.dm_db_partition_stats ps ON ps.object_id = t.object_id "
                        + "LEFT JOIN sys.extended_properties ep "
                        + "ON ep.major_id = t.object_id AND ep.minor_id = 0 "
                        + "AND ep.name = 'MS_Description' "
                        + "WHERE s.name = " + quoteLiteral(sch)
                        + (catalog != null && !catalog.isEmpty()
                                ? " AND DB_NAME() = " + quoteLiteral(catalog) : "")
                        + " GROUP BY t.name, ep.value";
            }
            if (product.contains("h2")) {
                String sch = schema != null && !schema.isEmpty() ? schema : "PUBLIC";
                return "SELECT TABLE_NAME, ROW_COUNT_ESTIMATE, NULL, REMARKS "
                        + "FROM INFORMATION_SCHEMA.TABLES WHERE TABLE_SCHEMA = " + quoteLiteral(sch);
            }
            return null;
        }

        private static boolean contains(String[] arr, String value) {
            for (String s : arr) if (s.equalsIgnoreCase(value)) return true;
            return false;
        }

        private void addTables(List<Map<String, Object>> out, DatabaseMetaData md,
                               String catalog, String schema, String[] types) throws SQLException {
            ResultSet rs = md.getTables(catalog, schema, "%", types);
            try {
                while (rs.next()) {
                    Map<String, Object> m = Json.map();
                    m.put("type", rs.getString("TABLE_TYPE"));
                    m.put("catalog", rs.getString("TABLE_CAT"));
                    m.put("schema", rs.getString("TABLE_SCHEM"));
                    m.put("name", rs.getString("TABLE_NAME"));
                    m.put("remark", nvl(rs.getString("REMARKS")));
                    out.add(m);
                }
            } finally {
                rs.close();
            }
        }

        private void addRoutines(List<Map<String, Object>> out, DatabaseMetaData md,
                                 String catalog, String schema, boolean function) {
            try {
                // getFunctions() exposes ROUTINE_TYPE; getProcedures() exposes
                // PROCEDURE_TYPE (1=procedure, 2=function) on MySQL/MariaDB.
                ResultSet rs = function
                        ? md.getFunctions(catalog, schema, "%")
                        : md.getProcedures(catalog, schema, "%");
                try {
                    while (rs.next()) {
                        if (!function) {
                            try {
                                if (rs.getInt("PROCEDURE_TYPE") == 2) continue;
                            } catch (SQLException ignored) {}
                            try {
                                String rt = rs.getString("ROUTINE_TYPE");
                                if (rt != null && "FUNCTION".equalsIgnoreCase(rt)) continue;
                            } catch (SQLException ignored) {}
                        }
                        Map<String, Object> m = Json.map();
                        m.put("type", function ? "FUNCTION" : "PROCEDURE");
                        if (function) {
                            m.put("catalog", rs.getString("FUNCTION_CAT"));
                            m.put("schema", rs.getString("FUNCTION_SCHEM"));
                            m.put("name", rs.getString("FUNCTION_NAME"));
                        } else {
                            m.put("catalog", rs.getString("PROCEDURE_CAT"));
                            m.put("schema", rs.getString("PROCEDURE_SCHEM"));
                            m.put("name", rs.getString("PROCEDURE_NAME"));
                        }
                        m.put("remark", nvl(rs.getString("REMARKS")));
                        out.add(m);
                    }
                } finally {
                    rs.close();
                }
            } catch (Throwable t) {
                System.err.println("[metadata] routines: " + t.getMessage());
            }
        }

        List<Map<String, Object>> columns(String catalog, String schema, String table)
                throws SQLException {
            Set<String> pks = new LinkedHashSet<String>();
            try {
                ResultSet rs = conn.getMetaData().getPrimaryKeys(catalog, schema, table);
                try {
                    while (rs.next()) pks.add(rs.getString("COLUMN_NAME"));
                } finally { rs.close(); }
            } catch (Throwable ignored) {}

            List<Map<String, Object>> out = new ArrayList<Map<String, Object>>();
            ResultSet rs = conn.getMetaData().getColumns(catalog, schema, table, "%");
            try {
                while (rs.next()) {
                    Map<String, Object> m = Json.map();
                    m.put("ordinal", rs.getInt("ORDINAL_POSITION"));
                    m.put("name", rs.getString("COLUMN_NAME"));
                    String typeName = rs.getString("TYPE_NAME");
                    int jdbcType = rs.getInt("DATA_TYPE");
                    m.put("typeName", typeName == null ? typeName(jdbcType) : typeName);
                    m.put("jdbcType", jdbcType);
                    m.put("size", rs.getInt("COLUMN_SIZE"));
                    m.put("decimalDigits", rs.getInt("DECIMAL_DIGITS"));
                    m.put("nullable", rs.getInt("NULLABLE") != DatabaseMetaData.columnNoNulls);
                    m.put("defaultValue", nvl(rs.getString("COLUMN_DEF")));
                    m.put("remark", nvl(rs.getString("REMARKS")));
                    m.put("autoIncrement", "YES".equalsIgnoreCase(nvl(rs.getString("IS_AUTOINCREMENT"))));
                    m.put("primaryKey", pks.contains(rs.getString("COLUMN_NAME")));
                    out.add(m);
                }
            } finally {
                rs.close();
            }
            return out;
        }

        List<Map<String, Object>> indexes(String catalog, String schema, String table)
                throws SQLException {
            List<Map<String, Object>> out = new ArrayList<Map<String, Object>>();
            ResultSet rs = conn.getMetaData().getIndexInfo(catalog, schema, table, false, false);
            try {
                while (rs.next()) {
                    Map<String, Object> m = Json.map();
                    m.put("name", rs.getString("INDEX_NAME"));
                    m.put("column", rs.getString("COLUMN_NAME"));
                    m.put("unique", !rs.getBoolean("NON_UNIQUE"));
                    m.put("ordinal", rs.getShort("ORDINAL_POSITION"));
                    m.put("type", rs.getShort("TYPE"));
                    out.add(m);
                }
            } finally {
                rs.close();
            }
            return out;
        }

        List<Map<String, Object>> foreignKeys(String catalog, String schema, String table)
                throws SQLException {
            List<Map<String, Object>> out = new ArrayList<Map<String, Object>>();
            ResultSet rs = conn.getMetaData().getImportedKeys(catalog, schema, table);
            try {
                while (rs.next()) {
                    Map<String, Object> m = Json.map();
                    m.put("name", rs.getString("FK_NAME"));
                    m.put("fkColumn", rs.getString("FKCOLUMN_NAME"));
                    m.put("pkCatalog", rs.getString("PKTABLE_CAT"));
                    m.put("pkSchema", rs.getString("PKTABLE_SCHEM"));
                    m.put("pkTable", rs.getString("PKTABLE_NAME"));
                    m.put("pkColumn", rs.getString("PKCOLUMN_NAME"));
                    m.put("updateRule", rs.getShort("UPDATE_RULE"));
                    m.put("deleteRule", rs.getShort("DELETE_RULE"));
                    out.add(m);
                }
            } finally {
                rs.close();
            }
            return out;
        }

        /** JDBC 4.3 getTriggers is available on Java 9+; keep Java 8 source compatibility via reflection. */
        List<Map<String, Object>> triggers(String catalog, String schema, String table) {
            List<Map<String, Object>> out = new ArrayList<Map<String, Object>>();
            try {
                DatabaseMetaData md = conn.getMetaData();
                java.lang.reflect.Method method = md.getClass()
                        .getMethod("getTriggers", String.class, String.class, String.class);
                ResultSet rs = (ResultSet) method.invoke(md, catalog, schema, table);
                try {
                    while (rs.next()) {
                        Map<String, Object> m = Json.map();
                        m.put("name", nvl(rs.getString("TRIGGER_NAME")));
                        m.put("type", nvl(rs.getString("TRIGGER_TYPE")));
                        m.put("timing", nvl(rs.getString("TIMING_ATTR")));
                        m.put("remark", nvl(rs.getString("REMARKS")));
                        out.add(m);
                    }
                } finally {
                    rs.close();
                }
            } catch (Throwable ignored) {
                // Driver or runtime does not support getTriggers.
            }
            return out;
        }

        Map<String, Object> ddl(String catalog, String schema, String name, String type)
                throws SQLException {
            String q = quoteIdent(catalog, schema, name);
            if ("TABLE".equalsIgnoreCase(type) || "VIEW".equalsIgnoreCase(type)) {
                try {
                    Statement st = conn.createStatement();
                    try {
                        ResultSet rs = st.executeQuery("SHOW CREATE TABLE " + q);
                        try {
                            if (rs.next()) {
                                Map<String, Object> m = Json.map();
                                m.put("sql", nvl(rs.getString(2)));
                                return m;
                            }
                        } finally { rs.close(); }
                    } finally { st.close(); }
                } catch (Throwable ignored) {
                    // Not MySQL-compatible; generate from metadata below.
                }
                StringBuilder sb = new StringBuilder();
                sb.append("CREATE ").append(type.toUpperCase(Locale.ROOT)).append(" ")
                        .append(q).append(" (\n");
                List<Map<String, Object>> cols = columns(catalog, schema, name);
                for (int i = 0; i < cols.size(); i++) {
                    Map<String, Object> c = cols.get(i);
                    if (i > 0) sb.append(",\n");
                    sb.append("  ").append(quoteSimple(Json.asString(c.get("name"), "")))
                            .append(" ").append(Json.asString(c.get("typeName"), "VARCHAR"));
                    long size = Json.asLong(c.get("size"), 0);
                    if (size > 0 && typeUsesSize(Json.asString(c.get("typeName"), ""))) {
                        sb.append("(").append(size).append(")");
                    }
                    if (!Json.asBool(c.get("nullable"), true)) sb.append(" NOT NULL");
                }
                sb.append("\n);");
                Map<String, Object> m = Json.map();
                m.put("sql", sb.toString());
                return m;
            }
            Map<String, Object> m = Json.map();
            m.put("sql", "-- DDL retrieval is not supported for " + type + ": " + name);
            return m;
        }

        private static boolean typeUsesSize(String typeName) {
            String t = typeName.toUpperCase(Locale.ROOT);
            return t.contains("CHAR") || t.contains("TEXT") || t.contains("BINARY")
                    || t.contains("DECIMAL") || t.contains("NUMERIC") || t.contains("FLOAT")
                    || t.contains("TIME") || t.contains("INTERVAL");
        }

        /** Export tables/views to a .sql file: optional DDL and/or INSERT rows. */
        Map<String, Object> exportSql(Map<String, Object> p) throws Exception {
            String catalog = Json.asString(p.get("catalog"), null);
            String schema = Json.asString(p.get("schema"), null);
            List<String> names = new ArrayList<String>(Json.asStringList(p.get("tables")));
            List<String> types = Json.asStringList(p.get("types"));
            boolean includeSchema = Json.asBool(p.get("includeSchema"), true);
            boolean includeData = Json.asBool(p.get("includeData"), true);
            boolean gzip = Json.asBool(p.get("gzip"), false);
            int batchSize = (int) Math.max(1, Math.min(1000, Json.asLong(p.get("batchSize"), 100)));
            String file = Json.asString(p.get("file"), "");
            if (file.isEmpty()) throw new SQLException("导出文件路径为空");
            if (!includeSchema && !includeData) throw new SQLException("请至少选择表结构或数据");
            if (names.isEmpty()) {
                for (Map<String, Object> o : objects(catalog, schema,
                        Arrays.asList("TABLE", "VIEW"))) {
                    String name = Json.asString(o.get("name"), "");
                    if (!name.isEmpty()) {
                        names.add(name);
                        types.add(Json.asString(o.get("type"), "TABLE"));
                    }
                }
            }
            String target = gzip && !file.toLowerCase(Locale.ROOT).endsWith(".gz") ? file + ".gz" : file;
            List<String> failed = new ArrayList<String>();
            long rows = 0;
            java.io.OutputStream raw = new java.io.FileOutputStream(target);
            java.io.Writer out = new java.io.BufferedWriter(new java.io.OutputStreamWriter(
                    gzip ? new java.util.zip.GZIPOutputStream(raw) : raw, StandardCharsets.UTF_8));
            try {
                out.write("-- RustDB Workbench SQL export\n");
                out.write("-- generated: " + new Timestamp(System.currentTimeMillis()) + "\n\n");
                for (int i = 0; i < names.size(); i++) {
                    String name = names.get(i);
                    String type = i < types.size() ? types.get(i) : "TABLE";
                    try {
                        out.write("-- ------------------------------\n-- " + name
                                + "\n-- ------------------------------\n");
                        if (includeSchema) {
                            String ddlSql = Json.asString(
                                    ddl(catalog, schema, name, type).get("sql"), "").trim();
                            ddlSql = addIfNotExists(ddlSql);
                            if (!ddlSql.isEmpty()) {
                                out.write(ddlSql);
                                if (!ddlSql.endsWith(";")) out.write(";");
                                out.write("\n\n");
                            }
                        }
                        if (includeData) {
                            rows += writeInserts(out, catalog, schema, name, batchSize);
                        }
                    } catch (Throwable t) {
                        failed.add(name + ": " + t.getMessage());
                    }
                }
                out.flush();
            } finally {
                try { out.close(); } catch (Throwable ignored) {}
            }
            Map<String, Object> result = Json.map();
            result.put("file", target);
            result.put("tables", names.size() - failed.size());
            result.put("rows", rows);
            result.put("bytes", new File(target).length());
            result.put("failed", failed);
            return result;
        }

        /** Streams selected tables to UTF-8 BOM CSV file(s), one file per table. */
        Map<String, Object> exportCsv(Map<String, Object> p) throws Exception {
            String catalog = Json.asString(p.get("catalog"), null);
            String schema = Json.asString(p.get("schema"), null);
            List<String> names = new ArrayList<String>(Json.asStringList(p.get("tables")));
            boolean gzip = Json.asBool(p.get("gzip"), false);
            String file = Json.asString(p.get("file"), "");
            if (file.isEmpty()) throw new SQLException("导出文件路径为空");
            if (names.isEmpty()) {
                for (Map<String, Object> o : objects(catalog, schema, Arrays.asList("TABLE", "VIEW"))) {
                    String name = Json.asString(o.get("name"), "");
                    if (!name.isEmpty()) names.add(name);
                }
            }
            List<String> files = new ArrayList<String>();
            List<String> failed = new ArrayList<String>();
            long rows = 0;
            String stem = file;
            int dot = file.lastIndexOf('.');
            if (dot > 0) stem = file.substring(0, dot);
            for (int i = 0; i < names.size(); i++) {
                String name = names.get(i);
                String target = names.size() == 1 ? file : stem + "_" + safeExportName(name) + ".csv";
                if (gzip && !target.toLowerCase(Locale.ROOT).endsWith(".gz")) target += ".gz";
                try {
                    java.io.OutputStream raw = new java.io.FileOutputStream(target);
                    java.io.Writer out = new java.io.BufferedWriter(new java.io.OutputStreamWriter(
                            gzip ? new java.util.zip.GZIPOutputStream(raw) : raw, StandardCharsets.UTF_8));
                    try {
                        out.write('\ufeff');
                        rows += writeCsv(out, catalog, schema, name);
                    } finally {
                        try { out.close(); } catch (Throwable ignored) {}
                    }
                    files.add(target);
                } catch (Throwable t) {
                    failed.add(name + ": " + t.getMessage());
                }
            }
            Map<String, Object> result = Json.map();
            result.put("files", files);
            result.put("file", files.isEmpty() ? "" : files.get(0));
            result.put("tables", files.size());
            result.put("rows", rows);
            result.put("failed", failed);
            return result;
        }

        private static String safeExportName(String name) {
            return name.replaceAll("[^A-Za-z0-9_\\u4e00-\\u9fff.-]", "_");
        }

        private long writeCsv(java.io.Writer out, String catalog, String schema, String table)
                throws Exception {
            String q = quoteIdent(catalog, schema, table);
            Statement st = conn.createStatement(
                    ResultSet.TYPE_FORWARD_ONLY, ResultSet.CONCUR_READ_ONLY);
            long rows = 0;
            running = st;
            try {
                try {
                    st.setFetchSize(product.contains("mysql") ? Integer.MIN_VALUE : 1000);
                } catch (Throwable ignored) {}
                ResultSet rs = st.executeQuery("SELECT * FROM " + q);
                try {
                    ResultSetMetaData md = rs.getMetaData();
                    int count = md.getColumnCount();
                    StringBuilder head = new StringBuilder();
                    for (int i = 1; i <= count; i++) {
                        if (i > 1) head.append(',');
                        head.append(csvCell(md.getColumnLabel(i)));
                    }
                    out.write(head.toString());
                    out.write('\n');
                    while (rs.next()) {
                        StringBuilder line = new StringBuilder();
                        for (int i = 1; i <= count; i++) {
                            if (i > 1) line.append(',');
                            // Export must not reuse formatValue(): that one truncates
                            // binary/text for grid display and would lose data here.
                            line.append(csvCell(csvValue(rs, i)));
                        }
                        out.write(line.toString());
                        out.write('\n');
                        rows++;
                        if (rows % 500 == 0) out.flush();
                    }
                } finally {
                    try { rs.close(); } catch (Throwable ignored) {}
                }
            } finally {
                running = null;
                try { st.close(); } catch (Throwable ignored) {}
            }
            return rows;
        }

        private static String csvCell(String value) {
            if (value == null) return "";
            if (value.indexOf(',') < 0 && value.indexOf('"') < 0
                    && value.indexOf('\n') < 0 && value.indexOf('\r') < 0) {
                return value;
            }
            return '"' + value.replace("\"", "\"\"") + '"';
        }

        /** Full-fidelity cell text for CSV export: no truncation of LOBs, NULL stays empty. */
        private String csvValue(ResultSet rs, int index) {
            Object v;
            try {
                v = rs.getObject(index);
            } catch (SQLException e) {
                return "";
            }
            if (v == null) return "";
            try {
                if (v instanceof byte[]) {
                    return "0x" + hex((byte[]) v);
                }
                if (v instanceof java.sql.Blob) {
                    java.sql.Blob blob = (java.sql.Blob) v;
                    return "0x" + hex(blob.getBytes(1, (int) blob.length()));
                }
                if (v instanceof java.sql.Clob) {
                    return readAll(((java.sql.Clob) v).getCharacterStream());
                }
                if (v instanceof java.io.Reader) {
                    return readAll((java.io.Reader) v);
                }
                return formatValue(v);
            } catch (Exception e) {
                // Report the failure inside the cell instead of silently exporting an
                // empty value that looks like NULL.
                return "<读取失败: " + e.getMessage() + ">";
            }
        }

        private static String readAll(java.io.Reader reader) throws java.io.IOException {
            if (reader == null) return "";
            try {
                StringBuilder sb = new StringBuilder();
                char[] buf = new char[8192];
                int n;
                while ((n = reader.read(buf)) != -1) {
                    sb.append(buf, 0, n);
                }
                return sb.toString();
            } finally {
                try { reader.close(); } catch (Throwable ignored) {}
            }
        }

        /** Streams a .sql / .sql.gz script from disk and executes statements one by one. */
        Map<String, Object> executeFile(Map<String, Object> p) throws Exception {
            requireOpen();
            String file = Json.asString(p.get("file"), "");
            if (file.isEmpty()) throw new SQLException("脚本文件路径为空");
            long timeout = Json.asLong(p.get("timeout"), 30);
            boolean stopOnError = Json.asBool(p.get("stopOnError"), true);
            java.io.InputStream raw = new java.io.FileInputStream(file);
            java.io.BufferedReader reader = new java.io.BufferedReader(new java.io.InputStreamReader(
                    file.toLowerCase(Locale.ROOT).endsWith(".gz")
                            ? new java.util.zip.GZIPInputStream(raw) : raw,
                    StandardCharsets.UTF_8));
            long start = System.currentTimeMillis();
            int statements = 0;
            long updateCount = 0;
            List<Map<String, Object>> errors = new ArrayList<Map<String, Object>>();
            StatementStream stream = new StatementStream();
            boolean aborted = false;
            try {
                String line;
                boolean first = true;
                while ((line = reader.readLine()) != null) {
                    if (first) {
                        first = false;
                        if (!line.isEmpty() && line.charAt(0) == '\ufeff') line = line.substring(1);
                    }
                    List<String> found = stream.feed(line + '\n');
                    for (String stmtSql : found) {
                        statements++;
                        try {
                            updateCount += runFileStatement(stmtSql, timeout);
                        } catch (SQLException e) {
                            Map<String, Object> err = Json.map();
                            err.put("statement", statements);
                            err.put("message", e.getMessage() == null ? e.toString() : e.getMessage());
                            errors.add(err);
                            if (stopOnError) break;
                        }
                    }
                    if (stopOnError && !errors.isEmpty()) {
                        aborted = true;
                        break;
                    }
                }
                // The trailing statement (no final semicolon) must run even when the
                // caller keeps going after errors; only a real abort skips it.
                if (!aborted) {
                    for (String stmtSql : stream.finish()) {
                        statements++;
                        try {
                            updateCount += runFileStatement(stmtSql, timeout);
                        } catch (SQLException e) {
                            Map<String, Object> err = Json.map();
                            err.put("statement", statements);
                            err.put("message", e.getMessage() == null ? e.toString() : e.getMessage());
                            errors.add(err);
                        }
                    }
                }
            } finally {
                try { reader.close(); } catch (Throwable ignored) {}
            }
            Map<String, Object> result = Json.map();
            result.put("file", file);
            result.put("statements", statements);
            result.put("updateCount", updateCount);
            result.put("errors", errors);
            result.put("elapsedMs", System.currentTimeMillis() - start);
            return result;
        }

        private long runFileStatement(String stmtSql, long timeout) throws SQLException {
            if (readOnly && !isSelectOnly(stmtSql)) {
                throw new SQLException("Connection is read-only: write statements are blocked");
            }
            Statement st = conn.createStatement();
            running = st;
            try {
                st.setQueryTimeout((int) Math.max(1, timeout));
                st.execute(stmtSql);
                int count = st.getUpdateCount();
                return count > 0 ? count : 0;
            } finally {
                running = null;
                try { st.close(); } catch (Throwable ignored) {}
            }
        }

        /** Incrementally splits SQL text on top-level semicolons, respecting quotes/comments. */
        private static final class StatementStream {
            private final StringBuilder cur = new StringBuilder();
            private char quote = 0;
            private boolean lineComment = false;
            private boolean blockComment = false;

            List<String> feed(String text) {
                List<String> out = new ArrayList<String>();
                for (int i = 0; i < text.length(); i++) {
                    char c = text.charAt(i);
                    char next = i + 1 < text.length() ? text.charAt(i + 1) : 0;
                    if (lineComment) {
                        if (c == '\n') { lineComment = false; cur.append('\n'); }
                        continue;
                    }
                    if (blockComment) {
                        cur.append(c);
                        if (c == '*' && next == '/') { cur.append(next); i++; blockComment = false; }
                        continue;
                    }
                    if (quote != 0) {
                        cur.append(c);
                        if (c == quote) {
                            if (next == quote) { cur.append(next); i++; }
                            else quote = 0;
                        }
                        continue;
                    }
                    if (c == '-' && next == '-') { lineComment = true; cur.append(c).append(next); i++; continue; }
                    if (c == '/' && next == '*') { blockComment = true; cur.append(c).append(next); i++; continue; }
                    if (c == '\'' || c == '"' || c == '`') { quote = c; cur.append(c); continue; }
                    if (c == ';') {
                        String stmt = cur.toString().trim();
                        cur.setLength(0);
                        if (!stmt.isEmpty()) out.add(stmt);
                    } else {
                        cur.append(c);
                    }
                }
                return out;
            }

            List<String> finish() {
                String stmt = cur.toString().trim();
                cur.setLength(0);
                return stmt.isEmpty() ? Collections.<String>emptyList() : Collections.singletonList(stmt);
            }
        }

        /** Batch-inserts mapped rows with a PreparedStatement, respecting the session's
         *  auto-commit / manual transaction mode. Errors are reported with 1-based row numbers. */
        Map<String, Object> importRows(Map<String, Object> p) throws SQLException {
            requireOpen();
            if (readOnly) throw new SQLException("Connection is read-only: import is blocked");
            String catalog = Json.asString(p.get("catalog"), null);
            String schema = Json.asString(p.get("schema"), null);
            String table = Json.asString(p.get("table"), "");
            List<String> columns = Json.asStringList(p.get("columns"));
            List<Object> rows = Json.asArray(p.get("rows"));
            if (table.trim().isEmpty()) throw new SQLException("Import target table is empty");
            if (columns.isEmpty()) throw new SQLException("Import target columns are empty");

            StringBuilder sql = new StringBuilder("INSERT INTO ").append(quoteIdent(catalog, schema, table))
                    .append(" (");
            for (int i = 0; i < columns.size(); i++) {
                if (i > 0) sql.append(", ");
                sql.append(quoteSimple(columns.get(i), identifierQuote()));
            }
            sql.append(") VALUES (");
            for (int i = 0; i < columns.size(); i++) {
                if (i > 0) sql.append(", ");
                sql.append('?');
            }
            sql.append(')');

            int batchSize = (int) Math.max(1, Math.min(10000, Json.asLong(p.get("batchSize"), 500)));
            boolean stopOnError = Json.asBool(p.get("stopOnError"), true);
            long start = System.currentTimeMillis();
            int inserted = 0;
            int failed = 0;
            List<Map<String, Object>> errors = new ArrayList<Map<String, Object>>();
            boolean autoCommit = conn.getAutoCommit();
            PreparedStatement ps = conn.prepareStatement(sql.toString());
            running = ps;
            try {
                for (int r = 0; r < rows.size(); r++) {
                    List<Object> values = Json.asArray(rows.get(r));
                    for (int i = 0; i < columns.size(); i++) {
                        Object v = i < values.size() ? values.get(i) : null;
                        if (v == null) {
                            // Types.NULL is rejected by Oracle/达梦 (ORA-17004); a typed
                            // setObject(null) lets the driver infer the column type.
                            ps.setObject(i + 1, null);
                        } else {
                            ps.setString(i + 1, String.valueOf(v));
                        }
                    }
                    ps.addBatch();
                    if ((r + 1) % batchSize == 0 || r + 1 == rows.size()) {
                        int from = (r / batchSize) * batchSize;
                        try {
                            ps.executeBatch();
                            inserted += r + 1 - from;
                        } catch (SQLException batchErr) {
                            // JDBC drivers may have already executed some rows of the batch
                            // before the failure; honour getUpdateCounts() so successful rows
                            // are never inserted twice.
                            int succeeded = 0;
                            if (batchErr instanceof java.sql.BatchUpdateException) {
                                int[] counts = ((java.sql.BatchUpdateException) batchErr).getUpdateCounts();
                                if (counts != null) {
                                    for (int c : counts) {
                                        if (c >= 0 || c == Statement.SUCCESS_NO_INFO) succeeded++;
                                        else break;
                                    }
                                }
                            }
                            inserted += succeeded;
                            ps.clearBatch();
                            for (int j = from + succeeded; j <= r; j++) {
                                List<Object> rv = Json.asArray(rows.get(j));
                                for (int i = 0; i < columns.size(); i++) {
                                    Object v = i < rv.size() ? rv.get(i) : null;
                                    if (v == null) ps.setNull(i + 1, Types.NULL);
                                    else ps.setString(i + 1, String.valueOf(v));
                                }
                                try {
                                    ps.executeUpdate();
                                    inserted++;
                                } catch (SQLException rowErr) {
                                    failed++;
                                    Map<String, Object> err = Json.map();
                                    err.put("row", j + 1);
                                    err.put("message", rowErr.getMessage() == null
                                            ? rowErr.toString() : rowErr.getMessage());
                                    errors.add(err);
                                    if (stopOnError) break;
                                }
                            }
                            if (stopOnError) break;
                        }
                        ps.clearBatch();
                    }
                }
            } finally {
                running = null;
                try { ps.close(); } catch (Throwable ignored) {}
            }
            Map<String, Object> result = Json.map();
            result.put("inserted", inserted);
            result.put("rows", rows.size());
            result.put("failed", failed);
            result.put("errors", errors);
            result.put("autoCommit", autoCommit);
            result.put("elapsedMs", System.currentTimeMillis() - start);
            return result;
        }

        private String identifierQuote() throws SQLException {
            String q = safe(conn.getMetaData()::getIdentifierQuoteString);
            return (q == null || q.trim().isEmpty()) ? "\"" : q.trim();
        }

        /**
         * Adds `IF NOT EXISTS` where the dialect supports it. Oracle, SQL Server and DB2
         * keep the plain CREATE emitted by their metadata so the script stays valid.
         */
        private String addIfNotExists(String sql) {
            String s = sql == null ? "" : sql.trim();
            if (s.isEmpty() || s.toUpperCase(Locale.ROOT).contains("IF NOT EXISTS")) return s;
            boolean supported = product.contains("mysql") || product.contains("mariadb")
                    || product.contains("postgres") || product.contains("sqlite")
                    || product.contains("h2") || product.contains("clickhouse");
            if (!supported) return s;
            String upper = s.toUpperCase(Locale.ROOT);
            for (String prefix : new String[] { "CREATE TABLE", "CREATE VIEW" }) {
                if (upper.startsWith(prefix)) {
                    return s.substring(0, prefix.length()) + " IF NOT EXISTS"
                            + s.substring(prefix.length());
                }
            }
            return s;
        }

        private long writeInserts(java.io.Writer out, String catalog, String schema,
                                  String table, int batchSize) throws Exception {
            String q = quoteIdent(catalog, schema, table);
            String identQuote = identifierQuote();
            Statement st = conn.createStatement(
                    ResultSet.TYPE_FORWARD_ONLY, ResultSet.CONCUR_READ_ONLY);
            long rows = 0;
            running = st;
            try {
                try {
                    st.setFetchSize(product.contains("mysql") ? Integer.MIN_VALUE : 1000);
                } catch (Throwable ignored) {
                    // Drivers without streaming support fall back to their default.
                }
                ResultSet rs = st.executeQuery("SELECT * FROM " + q);
                try {
                    ResultSetMetaData md = rs.getMetaData();
                    int count = md.getColumnCount();
                    StringBuilder cols = new StringBuilder();
                    for (int i = 1; i <= count; i++) {
                        if (i > 1) cols.append(", ");
                        cols.append(quoteSimple(md.getColumnName(i), identQuote));
                    }
                    String head = "INSERT INTO " + q + " (" + cols + ") VALUES ";
                    StringBuilder batch = new StringBuilder();
                    int pending = 0;
                    while (rs.next()) {
                        if (pending > 0) batch.append(",\n");
                        batch.append('(');
                        for (int i = 1; i <= count; i++) {
                            if (i > 1) batch.append(", ");
                            batch.append(literal(rs.getObject(i)));
                        }
                        batch.append(')');
                        pending++;
                        rows++;
                        if (pending >= batchSize) {
                            out.write(head);
                            out.write(batch.toString());
                            out.write(";\n");
                            batch.setLength(0);
                            pending = 0;
                            if (rows % 500 == 0) out.flush();
                        }
                    }
                    if (pending > 0) {
                        out.write(head);
                        out.write(batch.toString());
                        out.write(";\n");
                    }
                } finally {
                    try { rs.close(); } catch (Throwable ignored) {}
                }
            } finally {
                running = null;
                try { st.close(); } catch (Throwable ignored) {}
            }
            out.write("\n");
            return rows;
        }

        private String literal(Object value) throws Exception {
            if (value == null) return "NULL";
            if (value instanceof byte[]) return hexLiteral((byte[]) value);
            if (value instanceof Boolean) {
                boolean word = product.contains("postgres") || product.contains("h2")
                        || product.contains("sqlite");
                if (word) return ((Boolean) value) ? "TRUE" : "FALSE";
                return ((Boolean) value) ? "1" : "0";
            }
            if (value instanceof BigDecimal) return ((BigDecimal) value).toPlainString();
            if (value instanceof Number) return String.valueOf(value);
            if (value instanceof Timestamp || value instanceof Time
                    || value instanceof java.sql.Date) {
                return quoteLiteral(String.valueOf(value));
            }
            if (value instanceof java.sql.Blob) {
                java.sql.Blob blob = (java.sql.Blob) value;
                return hexLiteral(blob.getBytes(1, (int) blob.length()));
            }
            if (value instanceof java.sql.Clob) {
                java.sql.Clob clob = (java.sql.Clob) value;
                return quoteLiteral(clob.getSubString(1, (int) clob.length()));
            }
            if (value instanceof java.io.Reader) {
                java.io.Reader reader = (java.io.Reader) value;
                StringBuilder sb = new StringBuilder();
                char[] buf = new char[4096];
                int n;
                while ((n = reader.read(buf)) != -1) sb.append(buf, 0, n);
                reader.close();
                return quoteLiteral(sb.toString());
            }
            return quoteLiteral(String.valueOf(value));
        }

        private String hexLiteral(byte[] bytes) {
            String hex = hex(bytes);
            if (product.contains("sqlserver")) return "0x" + hex;
            if (product.contains("oracle")) return "HEXTORAW('" + hex + "')";
            if (product.contains("postgres")) return "'\\x" + hex + "'";
            return "X'" + hex + "'";
        }

        private static String quoteLiteral(String text) {
            return "'" + text.replace("'", "''") + "'";
        }

        Map<String, Object> openTable(Map<String, Object> p) throws SQLException {            String catalog = Json.asString(p.get("catalog"), null);
            String schema = Json.asString(p.get("schema"), null);
            String table = Json.asString(p.get("table"), "");
            if (table.isEmpty()) throw new SQLException("Table name is empty");
            StringBuilder base = new StringBuilder("SELECT * FROM ")
                    .append(quoteIdent(catalog, schema, table));
            String where = Json.asString(p.get("where"), null);
            String orderBy = Json.asString(p.get("orderBy"), null);
            long limit = Json.asLong(p.get("limit"), 0);
            long offset = Json.asLong(p.get("offset"), 0);
            if (where != null && !where.trim().isEmpty()) {
                base.append(" WHERE ").append(where.trim());
            }
            String sql = pagedQuery(base.toString(), orderBy, limit, offset);
            return executeSql(sql, Math.max(limit, Json.asLong(p.get("maxRows"), 500)),
                    Json.asLong(p.get("timeout"), 30), (int) Json.asLong(p.get("fetchSize"), 200),
                    false, false, readOnly);
        }

        /**
         * Appends the dialect-specific row window. LIMIT/OFFSET is only valid on MySQL,
         * PostgreSQL, SQLite, H2, ClickHouse and friends; Oracle, SQL Server and DB2 need
         * different syntax or the data grid fails outright on those servers.
         */
        String pagedQuery(String base, String orderBy, long limit, long offset) {
            String order = orderBy == null ? "" : orderBy.trim();
            boolean hasOrder = !order.isEmpty();
            String ordered = hasOrder ? base + " ORDER BY " + order : base;
            if (limit <= 0) {
                return ordered;
            }
            if (product.contains("oracle")) {
                if (majorVersion >= 12) {
                    // Oracle 12c+ supports the standard row limiting clause.
                    return ordered + " OFFSET " + offset + " ROWS FETCH NEXT " + limit + " ROWS ONLY";
                }
                // 11g and older: ROWNUM wrapper. With an offset an extra `rn_limit`
                // column is unavoidable because we cannot enumerate the columns here.
                String inner = hasOrder ? base + " ORDER BY " + order : base;
                if (offset <= 0) {
                    return "SELECT * FROM (" + inner + ") WHERE ROWNUM <= " + limit;
                }
                return "SELECT * FROM (SELECT inner_q.*, ROWNUM rn_limit FROM (" + inner
                        + ") inner_q WHERE ROWNUM <= " + (offset + limit) + ") WHERE rn_limit > " + offset;
            }
            if (product.contains("microsoft") || product.contains("sql server")) {
                // OFFSET/FETCH requires an ORDER BY on SQL Server 2012+.
                return ordered + (hasOrder ? "" : " ORDER BY (SELECT NULL)")
                        + " OFFSET " + offset + " ROWS FETCH NEXT " + limit + " ROWS ONLY";
            }
            if (product.contains("db2")) {
                return ordered + " OFFSET " + offset + " ROWS FETCH NEXT " + limit + " ROWS ONLY";
            }
            return ordered + " LIMIT " + limit + (offset > 0 ? " OFFSET " + offset : "");
        }

        Map<String, Object> explain(String sql, long timeout) throws SQLException {
            String trimmed = sql.trim();
            while (trimmed.endsWith(";")) trimmed = trimmed.substring(0, trimmed.length() - 1).trim();
            if (product.contains("oracle")) {
                executeSql("EXPLAIN PLAN FOR " + trimmed, 10, timeout, 0, false, false, false);
                try {
                    return executeSql("SELECT PLAN_TABLE_OUTPUT FROM TABLE(DBMS_XPLAN.DISPLAY())",
                            200, timeout, 100, false, false, true);
                } catch (SQLException e) {
                    throw new SQLException("执行计划已写入 PLAN_TABLE，但读取失败（需要 SELECT ON PLAN_TABLE 权限）: "
                            + e.getMessage(), e.getSQLState(), e.getErrorCode());
                }
            }
            if (product.contains("microsoft") || product.contains("sql server")) {
                throw new SQLException("SQL Server 暂不支持一键执行计划，请用 SET SHOWPLAN_ALL ON 批处理查看");
            }
            return executeSql("EXPLAIN " + trimmed, 200, timeout, 100, false, false, true);
        }

        Map<String, Object> executeSql(String sql, long maxRows, long timeout, int fetchSize,
                                       boolean allowMultiple, boolean generatedKeys,
                                       boolean readOnlyGuard) throws SQLException {
            if (sql == null || sql.trim().isEmpty()) {
                throw new SQLException("SQL is empty");
            }
            if (readOnlyGuard) {
                // Check every statement: `SELECT 1; DROP TABLE t` must never pass on the
                // strength of its first keyword.
                for (String stmtSql : splitStatements(sql)) {
                    if (!isSelectOnly(stmtSql)) {
                        throw new SQLException("Connection is read-only: write statements are blocked");
                    }
                }
            }
            long start = System.currentTimeMillis();
            List<String> statements = allowMultiple
                    ? splitStatements(sql)
                    : Collections.singletonList(sql.trim());
            List<Object> results = new ArrayList<Object>();
            long totalUpdate = 0;
            boolean truncated = false;
            for (String stmtSql : statements) {
                if (stmtSql.trim().isEmpty()) continue;
                Statement st = generatedKeys
                        ? conn.createStatement(ResultSet.TYPE_FORWARD_ONLY,
                                ResultSet.CONCUR_READ_ONLY,
                                Statement.RETURN_GENERATED_KEYS)
                        : conn.createStatement();
                running = st;
                try {
                    st.setQueryTimeout((int) Math.max(1, timeout));
                    if (fetchSize > 0) {
                        try { st.setFetchSize(fetchSize); } catch (Throwable ignored) {}
                    }
                    boolean hasRs = st.execute(stmtSql);
                    if (hasRs) {
                        ResultSet rs = st.getResultSet();
                        try {
                            Map<String, Object> block = readResultSet(rs, maxRows);
                            block.put("sql", stmtSql);
                            results.add(block);
                            if (Json.asBool(block.get("truncated"), false)) truncated = true;
                        } finally {
                            rs.close();
                        }
                    } else {
                        int count = st.getUpdateCount();
                        totalUpdate += count;
                        Map<String, Object> block = Json.map();
                        block.put("sql", stmtSql);
                        block.put("updateCount", count);
                        results.add(block);
                        if (generatedKeys && count > 0) {
                            try {
                                ResultSet keys = st.getGeneratedKeys();
                                if (keys != null) {
                                    try {
                                        Map<String, Object> keyBlock = readResultSet(keys, 100);
                                        if (!((List<?>) keyBlock.get("rows")).isEmpty()) {
                                            keyBlock.put("sql", "-- generated keys");
                                            results.add(keyBlock);
                                        }
                                    } finally { keys.close(); }
                                }
                            } catch (Throwable ignored) {}
                        }
                    }
                } finally {
                    running = null;
                    try { st.close(); } catch (Throwable ignored) {}
                }
            }
            Map<String, Object> out = Json.map();
            out.put("statements", results);
            out.put("elapsedMs", System.currentTimeMillis() - start);
            out.put("updateCount", totalUpdate);
            out.put("truncated", truncated);
            return out;
        }

        private Map<String, Object> readResultSet(ResultSet rs, long maxRows) throws SQLException {
            ResultSetMetaData md = rs.getMetaData();
            List<Object> columns = new ArrayList<Object>();
            int count = md.getColumnCount();
            for (int i = 1; i <= count; i++) {
                Map<String, Object> c = Json.map();
                c.put("name", md.getColumnName(i));
                c.put("label", md.getColumnLabel(i));
                c.put("typeName", md.getColumnTypeName(i));
                c.put("jdbcType", md.getColumnType(i));
                c.put("nullable", md.isNullable(i) != ResultSetMetaData.columnNoNulls);
                c.put("precision", md.getPrecision(i));
                c.put("scale", md.getScale(i));
                columns.add(c);
            }
            List<Object> rows = new ArrayList<Object>();
            boolean truncated = false;
            long cap = Math.max(0, maxRows);
            while (rs.next()) {
                if (cap > 0 && rows.size() >= cap) {
                    truncated = true;
                    break;
                }
                List<Object> row = new ArrayList<Object>(count);
                for (int i = 1; i <= count; i++) {
                    row.add(formatValue(rs.getObject(i)));
                }
                rows.add(row);
            }
            Map<String, Object> block = Json.map();
            block.put("columns", columns);
            block.put("rows", rows);
            block.put("rowCount", rows.size());
            block.put("truncated", truncated);
            return block;
        }

        private static String formatValue(Object v) {
            if (v == null) return null;
            if (v instanceof byte[]) {
                byte[] b = (byte[]) v;
                int len = Math.min(b.length, 64);
                StringBuilder sb = new StringBuilder(2 + len * 2);
                sb.append("0x");
                for (int i = 0; i < len; i++) {
                    sb.append(Character.forDigit((b[i] >> 4) & 0xf, 16));
                    sb.append(Character.forDigit(b[i] & 0xf, 16));
                }
                if (b.length > len) sb.append("…");
                return sb.toString();
            }
            if (v instanceof BigDecimal) return ((BigDecimal) v).toPlainString();
            if (v instanceof Timestamp || v instanceof Time || v instanceof java.sql.Date
                    || v instanceof Boolean || v instanceof Number || v instanceof String) {
                return String.valueOf(v);
            }
            if (v instanceof java.io.Reader) {
                try {
                    StringBuilder sb = new StringBuilder();
                    java.io.Reader r = (java.io.Reader) v;
                    char[] buf = new char[1024];
                    int n;
                    while ((n = r.read(buf)) != -1 && sb.length() < 4096) {
                        sb.append(buf, 0, n);
                    }
                    r.close();
                    return sb.toString();
                } catch (Exception ignored) {
                    return "<clob>";
                }
            }
            if (v instanceof java.sql.Blob) {
                try {
                    java.sql.Blob blob = (java.sql.Blob) v;
                    int len = (int) Math.min(blob.length(), 64);
                    return "0x" + hex(blob.getBytes(1, len)) + (blob.length() > len ? "…" : "");
                } catch (Exception ignored) {
                    return "<blob>";
                }
            }
            return String.valueOf(v);
        }

        private static String hex(byte[] b) {
            StringBuilder sb = new StringBuilder(b.length * 2);
            for (byte x : b) {
                sb.append(Character.forDigit((x >> 4) & 0xf, 16));
                sb.append(Character.forDigit(x & 0xf, 16));
            }
            return sb.toString();
        }

        String quoteIdent(String catalog, String schema, String name) throws SQLException {
            String q = safe(conn.getMetaData()::getIdentifierQuoteString);
            if (q == null || q.trim().isEmpty() || "\"".equals(q.trim())) q = "\"";
            StringBuilder sb = new StringBuilder();
            if (catalog != null && !catalog.isEmpty()) {
                sb.append(quoteSimple(catalog, q)).append('.');
            }
            if (schema != null && !schema.isEmpty()) {
                sb.append(quoteSimple(schema, q)).append('.');
            }
            return sb.append(quoteSimple(name, q)).toString();
        }

        private static String quoteSimple(String name) { return quoteSimple(name, "\""); }

        private static String quoteSimple(String name, String q) {
            return q + name.replace(q, q + q) + q;
        }

        private static final Set<String> WRITE_KEYWORDS = new LinkedHashSet<String>(
                Arrays.asList("INSERT", "UPDATE", "DELETE", "MERGE", "UPSERT", "REPLACE",
                        "CREATE", "DROP", "ALTER", "TRUNCATE", "RENAME", "GRANT", "REVOKE",
                        "CALL", "EXEC", "EXECUTE", "DO", "LOCK", "VACUUM", "REINDEX",
                        "ATTACH", "DETACH", "LOAD", "COPY", "SET", "BEGIN", "COMMIT",
                        "ROLLBACK", "SAVEPOINT"));

        /**
         * Keywords of a statement, ignoring string literals, quoted identifiers and comments,
         * so `SELECT 'DROP TABLE t'` is never mistaken for a write.
         */
        static List<String> keywords(String sql) {
            List<String> out = new ArrayList<String>();
            char quote = 0;
            boolean lineComment = false;
            boolean blockComment = false;
            int n = sql.length();
            for (int i = 0; i < n; i++) {
                char c = sql.charAt(i);
                char next = i + 1 < n ? sql.charAt(i + 1) : 0;
                if (lineComment) {
                    if (c == '\n') lineComment = false;
                    continue;
                }
                if (blockComment) {
                    if (c == '*' && next == '/') { i++; blockComment = false; }
                    continue;
                }
                if (quote != 0) {
                    if (c == quote) {
                        if (next == quote) i++;
                        else quote = 0;
                    }
                    continue;
                }
                if (c == '-' && next == '-') { i++; lineComment = true; continue; }
                if (c == '/' && next == '*') { i++; blockComment = true; continue; }
                if (c == '\'' || c == '"' || c == '`') { quote = c; continue; }
                if (Character.isLetter(c) && c < 128) {
                    int start = i;
                    while (i < n && sql.charAt(i) < 128
                            && (Character.isLetterOrDigit(sql.charAt(i)) || sql.charAt(i) == '_')) {
                        i++;
                    }
                    out.add(sql.substring(start, i).toUpperCase(Locale.ROOT));
                    i--;
                }
            }
            return out;
        }

        private static boolean isSelectOnly(String sql) {
            List<String> words = keywords(sql);
            if (words.isEmpty()) {
                return true;
            }
            String first = words.get(0);
            if ("EXPLAIN".equals(first)) {
                // PostgreSQL's EXPLAIN ANALYZE executes the statement for real.
                return words.size() < 2 || !"ANALYZE".equals(words.get(1));
            }
            if ("WITH".equals(first)) {
                // A CTE may terminate in INSERT / UPDATE / DELETE / MERGE.
                for (String w : words) {
                    if (WRITE_KEYWORDS.contains(w)) return false;
                }
                return true;
            }
            if ("SELECT".equals(first)) {
                // `SELECT ... INTO new_table` creates a table.
                return !words.contains("INTO");
            }
            return "SHOW".equals(first) || "DESCRIBE".equals(first) || "DESC".equals(first)
                    || "PRAGMA".equals(first) || "VALUES".equals(first);
        }

        static List<String> splitStatements(String sql) {
            List<String> out = new ArrayList<String>();
            StringBuilder cur = new StringBuilder();
            char quote = 0;
            boolean lineComment = false;
            boolean blockComment = false;
            int n = sql.length();
            for (int i = 0; i < n; i++) {
                char c = sql.charAt(i);
                char next = i + 1 < n ? sql.charAt(i + 1) : 0;
                if (lineComment) {
                    cur.append(c);
                    if (c == '\n') lineComment = false;
                    continue;
                }
                if (blockComment) {
                    cur.append(c);
                    if (c == '*' && next == '/') { cur.append(next); i++; blockComment = false; }
                    continue;
                }
                if (quote != 0) {
                    cur.append(c);
                    if (c == quote) {
                        if (next == quote) { cur.append(next); i++; }
                        else quote = 0;
                    }
                    continue;
                }
                if (c == '-' && next == '-') { lineComment = true; cur.append(c); continue; }
                if (c == '/' && next == '*') { blockComment = true; cur.append(c); continue; }
                if (c == '\'' || c == '"' || c == '`') { quote = c; cur.append(c); continue; }
                if (c == ';') {
                    String piece = stripComments(cur.toString()).trim();
                    if (!piece.isEmpty()) out.add(piece);
                    cur.setLength(0);
                    continue;
                }
                cur.append(c);
            }
            String piece = stripComments(cur.toString()).trim();
            if (!piece.isEmpty()) out.add(piece);
            return out;
        }

        static String stripComments(String sql) {
            StringBuilder sb = new StringBuilder(sql.length());
            char quote = 0;
            boolean line = false;
            boolean block = false;
            for (int i = 0; i < sql.length(); i++) {
                char c = sql.charAt(i);
                char next = i + 1 < sql.length() ? sql.charAt(i + 1) : 0;
                if (line) {
                    if (c == '\n') { line = false; sb.append('\n'); }
                    continue;
                }
                if (block) {
                    if (c == '*' && next == '/') { block = false; i++; sb.append(' '); }
                    continue;
                }
                if (quote != 0) {
                    sb.append(c);
                    if (c == quote) {
                        if (next == quote) { sb.append(next); i++; }
                        else quote = 0;
                    }
                    continue;
                }
                if (c == '-' && next == '-') { line = true; i++; continue; }
                if (c == '/' && next == '*') { block = true; i++; continue; }
                if (c == '\'' || c == '"' || c == '`') { quote = c; sb.append(c); continue; }
                sb.append(c);
            }
            return sb.toString();
        }

        private static String typeName(int jdbcType) {
            switch (jdbcType) {
                case Types.VARCHAR: return "VARCHAR";
                case Types.CHAR: return "CHAR";
                case Types.INTEGER: return "INTEGER";
                case Types.BIGINT: return "BIGINT";
                case Types.SMALLINT: return "SMALLINT";
                case Types.DECIMAL: return "DECIMAL";
                case Types.DOUBLE: return "DOUBLE";
                case Types.FLOAT: return "FLOAT";
                case Types.DATE: return "DATE";
                case Types.TIMESTAMP: return "TIMESTAMP";
                case Types.BLOB: return "BLOB";
                case Types.CLOB: return "CLOB";
                default: return "OTHER";
            }
        }

        private static String nvl(String s) { return s == null ? "" : s; }

        private interface SqlSupplier<T> { T get() throws SQLException; }

        private static <T> T safe(SqlSupplier<T> supplier) {
            try { return supplier.get(); } catch (Throwable t) { return null; }
        }
    }
}
