// Face Emo / Modular Avatar generated-asset precheck.
//
// Port of the read-only verification kit `faceemo_precheck.py` (kit item 172)
// SHA-256 A6313447E579359D2C7C146E7B350E1F735FF2E3D1B50E089EA681BF0DA230EA.
// The checker is intentionally free of UnityEngine/UnityEditor dependencies so
// the same source compiles both inside Unity Batchmode and in standalone tests.
//
// KaihenFactory integration extensions (both default off so the kit CLI behavior
// remains byte-for-byte equivalent unless explicitly requested):
//   --validate-target-avatar-path : Item 234 (BUG3) requires AV3Setting.TargetAvatarPath
//                                   to match "/" + saved variant root name.
//   --distinguish-default-shell   : Item 235 (BUG4) lets the empty default Face Emo
//                                   shell pass with a warning, while blocking
//                                   user-configured Unregistered-only or animation-less
//                                   Registered expressions.
// The kit original is never modified; the differences are isolated here.
//
// Exit codes: 0 = no blocking findings (warnings allowed), 1 = blocking findings,
// 2 = usage / project / artifact discovery error.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

namespace KaihenFactory {
    public sealed class FaceEmoPrecheckOptions {
        public string ProjectRoot = "";
        public string AvatarPrefab = "";
        public string SelectionId = "";
        public string ResultJson = "";
        public List<string> ExpectExpressions = new List<string>();
        public bool RequireRegistered;
        public bool ValidateTargetAvatarPath;
        public bool DistinguishDefaultShell;
        public bool EmitJson;
    }

    public sealed class FaceEmoPrecheckFinding {
        public string Level = "";
        public string Check = "";
        public string Detail = "";
        public string File = "";
        public string Field = "";
    }

    public sealed class FaceEmoPrecheckResult {
        public int ExitCode = 2;
        public string Error = "";
        public string AvatarPrefab = "";
        public string ProjectRoot = "";
        public List<FaceEmoPrecheckFinding> Findings = new List<FaceEmoPrecheckFinding>();
        public int PassCount;
        public int WarnCount;
        public int FailCount;
        public string SummaryLine = "";
    }

    public static class KaihenFaceEmoPrecheck {
        public const string SourceKitSha256 = "A6313447E579359D2C7C146E7B350E1F735FF2E3D1B50E089EA681BF0DA230EA";
        const string FaceEmoLauncherGuid = "f95fa6f118f057d43b99a38d869062c6";
        const string FaceEmoMenuRepositoryGuid = "a27497147d2a64643a03fadd236ad885";
        const string FaceEmoRestorationGuid = "9a44dd69b12f8e64294350e5f728904c";
        const string VrcAvatarDescriptorGuid = "67cc4cb7839cd3741b63733d5adf0442";

        sealed class Doc {
            public int ClassId;
            public string FileId = "";
            public bool Stripped;
            public string TypeName = "";
            public List<string> Lines = new List<string>();
        }

        sealed class Ref {
            public string FileId = "0";
            public string Guid = "";
            public string Type = "";
        }

        sealed class Report {
            public readonly List<FaceEmoPrecheckFinding> Items = new List<FaceEmoPrecheckFinding>();
            public void Add(string level, string check, string detail, string file = "", string field = "") {
                Items.Add(new FaceEmoPrecheckFinding { Level = level, Check = check, Detail = detail, File = file ?? "", Field = field ?? "" });
            }
            public void Passed(string check, string detail, string file = "", string field = "") { Add("PASS", check, detail, file, field); }
            public void Fail(string check, string detail, string file = "", string field = "") { Add("FAIL", check, detail, file, field); }
            public void Warn(string check, string detail, string file = "", string field = "") { Add("WARN", check, detail, file, field); }
            public void Info(string check, string detail, string file = "", string field = "") { Add("INFO", check, detail, file, field); }
            public int Count(string level) => Items.Count(x => x.Level == level);
        }

        static int Indent(string line) {
            var n = 0;
            while (n < line.Length && line[n] == ' ') n++;
            return n;
        }

        static string PyRepr(string value) {
            return "'" + (value ?? "").Replace("\\", "\\\\").Replace("'", "\\'") + "'";
        }

        static string PyListRepr(IEnumerable<string> values) {
            return "[" + string.Join(", ", values.Select(PyRepr)) + "]";
        }

        static List<string> JoinFlowLines(List<string> lines) {
            var output = new List<string>();
            string buf = null;
            var depth = 0;
            foreach (var raw in lines) {
                var line = raw.TrimEnd();
                if (buf != null) {
                    buf += " " + line.Trim();
                    depth += line.Count(c => c == '{' || c == '[') - line.Count(c => c == '}' || c == ']');
                    if (depth <= 0) {
                        output.Add(buf);
                        buf = null;
                        depth = 0;
                    }
                    continue;
                }
                var s = line.Trim();
                var opens = s.Count(c => c == '{' || c == '[');
                var closes = s.Count(c => c == '}' || c == ']');
                if ((s.IndexOf('{') >= 0 || s.IndexOf('[') >= 0) && opens > closes) {
                    buf = line;
                    depth = opens - closes;
                } else {
                    output.Add(line);
                }
            }
            if (buf != null) output.Add(buf);
            return output;
        }

        static readonly Regex DocHeaderRe = new Regex(@"^--- !u!(-?\d+) &(-?\d+)( stripped)?\s*$", RegexOptions.Compiled);

        static List<Doc> ParseDocs(string text) {
            var normalized = text.Replace("\r\n", "\n").Replace("\r", "\n");
            var rawLines = JoinFlowLines(normalized.Split('\n').ToList());
            var docs = new List<Doc>();
            Doc current = null;
            foreach (var line in rawLines) {
                var m = DocHeaderRe.Match(line);
                if (m.Success) {
                    if (current != null) docs.Add(current);
                    current = new Doc {
                        ClassId = int.Parse(m.Groups[1].Value, CultureInfo.InvariantCulture),
                        FileId = m.Groups[2].Value,
                        Stripped = m.Groups[3].Success,
                        Lines = new List<string>(),
                    };
                } else if (current != null) {
                    current.Lines.Add(line);
                }
            }
            if (current != null) docs.Add(current);
            foreach (var doc in docs) {
                foreach (var line in doc.Lines) {
                    if (!string.IsNullOrEmpty(line) && !line.StartsWith(" ") && !line.StartsWith("#") && line.TrimEnd().EndsWith(":")) {
                        doc.TypeName = line.Trim();
                        doc.TypeName = doc.TypeName.Substring(0, doc.TypeName.Length - 1);
                        break;
                    }
                }
            }
            return docs;
        }

        static Tuple<string, List<string>> GetBlock(List<string> lines, string key, int indent = 2) {
            var prefix = key + ":";
            for (var i = 0; i < lines.Count; i++) {
                var line = lines[i];
                if (Indent(line) != indent) continue;
                var stripped = line.Trim();
                if (!stripped.StartsWith(prefix, StringComparison.Ordinal)) continue;
                var rest = stripped.Substring(prefix.Length).Trim();
                if (rest.Length > 0) return Tuple.Create(rest, new List<string>());
                var block = new List<string>();
                var j = i + 1;
                while (j < lines.Count) {
                    var l = lines[j];
                    if (l.Trim().Length == 0) { j++; continue; }
                    var li = Indent(l);
                    if (li > indent || (li == indent && l.TrimStart().StartsWith("- ", StringComparison.Ordinal))) {
                        block.Add(l);
                        j++;
                    } else {
                        break;
                    }
                }
                return Tuple.Create("", block);
            }
            return Tuple.Create<string, List<string>>(null, new List<string>());
        }

        static readonly Regex UnicodeEscapeRe = new Regex(@"\\u([0-9a-fA-F]{4})", RegexOptions.Compiled);

        static string ParseScalar(string value) {
            if (value == null) return "";
            var s = value.Trim();
            if (s == "" || s == "~" || s == "null") return "";
            if (s.Length >= 2 && s[0] == '"' && s[s.Length - 1] == '"') {
                try {
                    var parsed = MiniJson.Parse(s);
                    if (parsed is string ps) return ps;
                } catch {
                }
                var body = s.Substring(1, s.Length - 2);
                body = UnicodeEscapeRe.Replace(body, m => ((char)int.Parse(m.Groups[1].Value, NumberStyles.HexNumber, CultureInfo.InvariantCulture)).ToString());
                body = body.Replace("\\\"", "\"").Replace("\\\\", "\\");
                return body;
            }
            if (s.Length >= 2 && s[0] == '\'' && s[s.Length - 1] == '\'') {
                return s.Substring(1, s.Length - 2).Replace("''", "'");
            }
            return s;
        }

        static string FieldScalar(List<string> lines, string key, int indent = 2) {
            var got = GetBlock(lines, key, indent);
            if (got.Item1 == null) return null;
            if (got.Item1.Length > 0) return ParseScalar(got.Item1);
            return "";
        }

        static readonly Regex RefFileIdRe = new Regex(@"fileID:\s*(-?\d+)", RegexOptions.Compiled);
        static readonly Regex RefGuidRe = new Regex(@"guid:\s*([0-9a-fA-F]{32})", RegexOptions.Compiled);
        static readonly Regex RefTypeRe = new Regex(@"type:\s*(\d+)", RegexOptions.Compiled);

        static Ref ParseRef(string value) {
            if (value == null) return null;
            var s = value.Trim();
            if (!s.StartsWith("{", StringComparison.Ordinal) || !s.Contains("fileID:")) return null;
            var fid = RefFileIdRe.Match(s);
            var guid = RefGuidRe.Match(s);
            var typ = RefTypeRe.Match(s);
            return new Ref {
                FileId = fid.Success ? fid.Groups[1].Value : "0",
                Guid = guid.Success ? guid.Groups[1].Value.ToLowerInvariant() : "",
                Type = typ.Success ? typ.Groups[1].Value : "",
            };
        }

        static List<string> SplitTopLevel(string s) {
            var parts = new List<string>();
            var buf = new StringBuilder();
            var depth = 0;
            var quote = '\0';
            foreach (var ch in s) {
                if (quote != '\0') {
                    buf.Append(ch);
                    if (ch == quote) quote = '\0';
                    continue;
                }
                if (ch == '"' || ch == '\'') {
                    quote = ch;
                    buf.Append(ch);
                } else if (ch == '[' || ch == '{') {
                    depth++;
                    buf.Append(ch);
                } else if (ch == ']' || ch == '}') {
                    depth--;
                    buf.Append(ch);
                } else if (ch == ',' && depth == 0) {
                    parts.Add(buf.ToString().Trim());
                    buf.Length = 0;
                } else {
                    buf.Append(ch);
                }
            }
            if (buf.ToString().Trim().Length > 0) parts.Add(buf.ToString().Trim());
            return parts;
        }

        // Items are either a scalar string or a normalized List<string> field block.
        static List<object> ParseListField(List<string> lines, string key, int indent = 2) {
            var got = GetBlock(lines, key, indent);
            var rest = got.Item1;
            var block = got.Item2;
            var result = new List<object>();
            if (rest == null) return result;
            if (rest.Length > 0) {
                if (rest == "[]") return result;
                if (rest.StartsWith("[", StringComparison.Ordinal) && rest.EndsWith("]", StringComparison.Ordinal)) {
                    var inner = rest.Substring(1, rest.Length - 2).Trim();
                    if (inner.Length == 0) return result;
                    foreach (var part in SplitTopLevel(inner)) result.Add(ParseScalar(part));
                    return result;
                }
                result.Add(ParseScalar(rest));
                return result;
            }
            if (block.Count == 0) return result;
            var itemLines = block.Where(l => l.TrimStart().StartsWith("- ", StringComparison.Ordinal)).ToList();
            if (itemLines.Count == 0) {
                foreach (var l in block) {
                    if (l.Trim().Length > 0) result.Add(ParseScalar(l.Trim()));
                }
                return result;
            }
            var baseIndent = itemLines.Min(Indent);
            var items = new List<List<string>>();
            List<string> cur = null;
            foreach (var l in block) {
                if (Indent(l) == baseIndent && l.TrimStart().StartsWith("- ", StringComparison.Ordinal)) {
                    if (cur != null) items.Add(cur);
                    cur = new List<string> { l };
                } else if (cur != null) {
                    cur.Add(l);
                }
            }
            if (cur != null) items.Add(cur);
            foreach (var raw in items) {
                var first = raw[0];
                var content = first.Substring(baseIndent + 1).TrimStart(' ');
                if (content.StartsWith("{", StringComparison.Ordinal) || content.StartsWith("[", StringComparison.Ordinal) || !content.Contains(":")) {
                    result.Add(ParseScalar(content));
                } else {
                    var normalized = new List<string> { new string(' ', baseIndent + 2) + content };
                    for (var i = 1; i < raw.Count; i++) normalized.Add(raw[i]);
                    result.Add(normalized);
                }
            }
            return result;
        }

        static string ItemField(object item, string key, int baseIndent = 4) {
            if (!(item is List<string> lines)) return null;
            var got = GetBlock(lines, key, baseIndent);
            if (got.Item1 == null) return null;
            if (got.Item1.Length > 0) return ParseScalar(got.Item1);
            return "";
        }

        static Tuple<string, List<string>> ItemFieldBlock(object item, string key, int baseIndent = 4) {
            if (!(item is List<string> lines)) return Tuple.Create<string, List<string>>(null, new List<string>());
            return GetBlock(lines, key, baseIndent);
        }

        static string NestedScalar(List<string> lines, string key) {
            var pat = new Regex(@"^\s*" + Regex.Escape(key) + @":\s*(.*)$");
            foreach (var line in lines) {
                var m = pat.Match(line);
                if (m.Success) return ParseScalar(m.Groups[1].Value);
            }
            return "";
        }

        static Ref NestedRef(List<string> lines, string key) {
            var pat = new Regex(@"^\s*" + Regex.Escape(key) + @":\s*(.*)$");
            foreach (var line in lines) {
                var m = pat.Match(line);
                if (m.Success) return ParseRef(m.Groups[1].Value);
            }
            return null;
        }

        sealed class UnityProject {
            public readonly string Root;
            readonly Dictionary<string, string> guidToPath = new Dictionary<string, string>();
            readonly Dictionary<string, List<Doc>> pathCache = new Dictionary<string, List<Doc>>();
            readonly Dictionary<string, string> textCache = new Dictionary<string, string>();
            bool packageCacheScanned;

            public UnityProject(string root) {
                Root = root;
                BuildGuidIndex("Assets");
                BuildGuidIndex("Packages");
            }

            static string NormalizeFull(string p) => Path.GetFullPath(p).Replace('\\', '/').TrimEnd('/');

            void BuildGuidIndex(string baseName) {
                var baseDir = Path.Combine(Root, baseName);
                if (!Directory.Exists(baseDir)) return;
                var metas = Directory.GetFiles(baseDir, "*.meta", SearchOption.AllDirectories);
                Array.Sort(metas, StringComparer.Ordinal);
                foreach (var meta in metas) {
                    try {
                        using (var fh = new StreamReader(meta, Encoding.UTF8, true)) {
                            for (var n = 0; n < 5; n++) {
                                var line = fh.ReadLine();
                                if (line == null) break;
                                var m = Regex.Match(line.Trim(), @"^guid:\s*([0-9a-fA-F]{32})\s*$");
                                if (m.Success) {
                                    var fullMeta = NormalizeFull(meta);
                                    var rel = fullMeta.Substring(NormalizeFull(Root).Length + 1);
                                    if (rel.EndsWith(".meta", StringComparison.Ordinal)) rel = rel.Substring(0, rel.Length - 5);
                                    var key = m.Groups[1].Value.ToLowerInvariant();
                                    if (!guidToPath.ContainsKey(key)) guidToPath[key] = rel;
                                    break;
                                }
                            }
                        }
                    } catch (IOException) {
                    } catch (UnauthorizedAccessException) {
                    }
                }
            }

            public string ResolveGuid(string guid) {
                if (string.IsNullOrEmpty(guid)) return null;
                var key = guid.ToLowerInvariant();
                if (guidToPath.TryGetValue(key, out var found)) return found;
                if (!packageCacheScanned) {
                    packageCacheScanned = true;
                    BuildGuidIndex("Library/PackageCache");
                    if (guidToPath.TryGetValue(key, out found)) return found;
                }
                return null;
            }

            public string Rel(string path) {
                string full;
                try {
                    full = NormalizeFull(Path.IsPathRooted(path) ? path : Path.Combine(Root, path));
                } catch {
                    return path ?? "";
                }
                var root = NormalizeFull(Root);
                if (full == root) return "";
                if (full.StartsWith(root + "/", StringComparison.OrdinalIgnoreCase)) return full.Substring(root.Length + 1);
                return full;
            }

            public string FullPath(string relPath) => Path.Combine(Root, relPath.Replace('/', Path.DirectorySeparatorChar));

            public bool Exists(string relPath) {
                if (string.IsNullOrEmpty(relPath)) return false;
                return File.Exists(FullPath(relPath));
            }

            public string Text(string relPath) {
                if (!textCache.TryGetValue(relPath, out var text)) {
                    text = File.ReadAllText(FullPath(relPath), Encoding.UTF8);
                    textCache[relPath] = text;
                }
                return text;
            }

            public List<Doc> Docs(string relPath) {
                if (!pathCache.TryGetValue(relPath, out var docs)) {
                    docs = ParseDocs(Text(relPath));
                    pathCache[relPath] = docs;
                }
                return docs;
            }

            public string MetaMainFileId(string relPath) {
                var meta = FullPath(relPath + ".meta");
                if (!File.Exists(meta)) return null;
                foreach (var line in File.ReadAllLines(meta, Encoding.UTF8)) {
                    var m = Regex.Match(line, @"^\s*mainObjectFileID:\s*(-?\d+)\s*$");
                    if (m.Success) return m.Groups[1].Value;
                }
                return null;
            }

            public string ScriptPath(Doc doc) {
                var reference = ParseRef(FieldScalar(doc.Lines, "m_Script", 2));
                if (reference == null || string.IsNullOrEmpty(reference.Guid)) return "";
                return ResolveGuid(reference.Guid) ?? "";
            }

            public string ScriptName(Doc doc) {
                var p = ScriptPath(doc);
                return string.IsNullOrEmpty(p) ? "" : Path.GetFileName(p);
            }

            public Dictionary<string, Doc> DocsById(string relPath) {
                var map = new Dictionary<string, Doc>();
                foreach (var d in Docs(relPath)) if (!map.ContainsKey(d.FileId)) map[d.FileId] = d;
                return map;
            }

            public List<Ref> PrefabInstances(string relPath) {
                var output = new List<Ref>();
                foreach (var d in Docs(relPath)) {
                    if (d.TypeName != "PrefabInstance") continue;
                    var reference = ParseRef(FieldScalar(d.Lines, "m_SourcePrefab", 2));
                    if (reference != null && !string.IsNullOrEmpty(reference.Guid)) output.Add(reference);
                }
                return output;
            }

            public sealed class PrefabRecord {
                public Ref Ref;
                public bool Root;
                public string FileId = "";
            }

            public List<PrefabRecord> PrefabInstanceRecords(string relPath) {
                var output = new List<PrefabRecord>();
                foreach (var d in Docs(relPath)) {
                    if (d.TypeName != "PrefabInstance") continue;
                    var reference = ParseRef(FieldScalar(d.Lines, "m_SourcePrefab", 2));
                    if (reference == null || string.IsNullOrEmpty(reference.Guid)) continue;
                    var parentRef = NestedRef(d.Lines, "m_TransformParent");
                    var isRoot = parentRef == null || parentRef.FileId == "" || parentRef.FileId == "0";
                    output.Add(new PrefabRecord { Ref = reference, Root = isRoot, FileId = d.FileId });
                }
                return output;
            }

            public Tuple<List<string>, List<string>> PrefabSourceChain(string relPath, int maxDepth = 32) {
                var chain = new List<string>();
                var notes = new List<string>();
                var seen = new HashSet<string>();
                string current = relPath;
                while (!string.IsNullOrEmpty(current) && !seen.Contains(current) && chain.Count < maxDepth) {
                    chain.Add(current);
                    seen.Add(current);
                    var records = PrefabInstanceRecords(current);
                    var rootRecords = records.Where(r => r.Root).ToList();
                    if (rootRecords.Count == 0) {
                        if (records.Count == 0) notes.Add(current + ": no PrefabInstance root parent");
                        break;
                    }
                    var inst = rootRecords[0];
                    var guid = inst.Ref.Guid;
                    var child = ResolveGuid(guid);
                    if (child == null) {
                        notes.Add(current + ": root m_SourcePrefab guid " + guid + " unresolvable");
                        break;
                    }
                    if (!child.ToLowerInvariant().EndsWith(".prefab", StringComparison.Ordinal) || !Exists(child)) {
                        notes.Add(current + ": root m_SourcePrefab guid " + guid + " -> " + child + " missing or not a prefab");
                        break;
                    }
                    if (seen.Contains(child)) {
                        notes.Add("prefab source chain cycle: " + current + " -> " + child);
                        break;
                    }
                    current = child;
                }
                if (!string.IsNullOrEmpty(current) && !seen.Contains(current) && chain.Count >= maxDepth) {
                    notes.Add("prefab source chain exceeded depth " + maxDepth + " at " + current);
                }
                return Tuple.Create(chain, notes);
            }
        }

        static int HexWordToInt32(string hex) {
            var u = uint.Parse(hex, NumberStyles.HexNumber, CultureInfo.InvariantCulture);
            return unchecked((int)u);
        }

        static List<int> ParseIntList(List<string> lines, string key, int indent = 2) {
            var items = ParseListField(lines, key, indent);
            var output = new List<int>();
            if (items.Count == 1 && items[0] is string single) {
                var s = single.Trim();
                if (s.Length >= 8 && s.Length % 8 == 0 && Regex.IsMatch(s, "^[0-9a-fA-F]+$")) {
                    for (var i = 0; i < s.Length; i += 8) output.Add(HexWordToInt32(s.Substring(i, 8)));
                    return output;
                }
            }
            foreach (var v in items) {
                if (v is string s) {
                    var trimmed = s.Trim();
                    if (trimmed == "" || trimmed == "[]") continue;
                    if (int.TryParse(trimmed, NumberStyles.Integer, CultureInfo.InvariantCulture, out var n)) output.Add(n);
                } else if (v is List<string> item) {
                    var value = ItemField(item, "value", indent + 2) ?? "";
                    if (value.Length > 0 && int.TryParse(value, NumberStyles.Integer, CultureInfo.InvariantCulture, out var n)) output.Add(n);
                }
            }
            return output;
        }

        static List<Ref> ParseRefList(List<string> lines, string key, int indent = 2) {
            var output = new List<Ref>();
            foreach (var v in ParseListField(lines, key, indent)) {
                Ref reference = null;
                if (v is string s) reference = ParseRef(s);
                if (reference == null && v is List<string> item) reference = NestedRef(item, "value");
                if (reference != null) output.Add(reference);
            }
            return output;
        }

        sealed class ModeInfo {
            public string Missing = "";
            public List<string> Path = new List<string>();
            public string FileId = "";
            public string Display = "";
            public string UseAnimationNameAsDisplayName = "";
            public string AnimationGuid = "";
            public List<string> BranchAnimationGuids = new List<string>();
            public bool ChangeDefaultFace;
            public bool HasAnimation;
        }

        sealed class MenuContainer {
            public string Missing = "";
            public string FileId = "";
            public string Name = "";
            public string Display = "";
            public List<string> Path = new List<string>();
            public List<int> Types = new List<int>();
            public List<string> Ids = new List<string>();
            public List<Ref> ModeRefs = new List<Ref>();
            public List<Ref> GroupRefs = new List<Ref>();
            public List<ModeInfo> Modes = new List<ModeInfo>();
            public List<MenuContainer> Groups = new List<MenuContainer>();
            public int RawTypes, RawIds, RawModes, RawGroups;
        }

        static ModeInfo ParseModeDoc(Dictionary<string, Doc> docsById, Ref reference, List<string> pathPrefix) {
            if (!docsById.TryGetValue(reference.FileId, out var md)) {
                return new ModeInfo { Missing = reference.FileId, Path = new List<string>(pathPrefix) };
            }
            var display = FieldScalar(md.Lines, "DisplayName", 2) ?? "";
            var useAnimName = FieldScalar(md.Lines, "UseAnimationNameAsDisplayName", 2) ?? "";
            // Item 253: Face Emo marks the default-face mode with ChangeDefaultFace=1.
            // Its Animation/Branches are legitimately empty (neutral face); it must not
            // be mistaken for an animation-less Registered user expression.
            var changeDefaultFace = FieldScalar(md.Lines, "ChangeDefaultFace", 2) ?? "";
            var isDefaultFace = changeDefaultFace == "1" || string.Equals(changeDefaultFace, "true", StringComparison.OrdinalIgnoreCase);
            var animRef = ParseRef(FieldScalar(md.Lines, "Animation", 2));
            var animGuid = "";
            if (animRef != null && docsById.TryGetValue(animRef.FileId, out var ad)) {
                animGuid = FieldScalar(ad.Lines, "GUID", 2) ?? "";
            }
            var branchGuids = new List<string>();
            foreach (var bref in ParseRefList(md.Lines, "Branches", 2)) {
                if (!docsById.TryGetValue(bref.FileId, out var bd)) continue;
                foreach (var key in new[] { "BaseAnimation", "LeftHandAnimation", "RightHandAnimation", "BothHandsAnimation" }) {
                    var r = ParseRef(FieldScalar(bd.Lines, key, 2));
                    if (r == null) continue;
                    if (docsById.TryGetValue(r.FileId, out var bad)) {
                        var g = FieldScalar(bad.Lines, "GUID", 2) ?? "";
                        if (g.Length > 0) branchGuids.Add(g);
                    }
                }
            }
            return new ModeInfo {
                FileId = reference.FileId,
                Path = new List<string>(pathPrefix),
                Display = display,
                UseAnimationNameAsDisplayName = useAnimName,
                AnimationGuid = animGuid,
                BranchAnimationGuids = branchGuids,
                ChangeDefaultFace = isDefaultFace,
                HasAnimation = animGuid.Length > 0 || branchGuids.Count > 0,
            };
        }

        static MenuContainer ParseMenuContainer(UnityProject project, string assetRel, Doc doc, List<string> pathPrefix) {
            var docsById = project.DocsById(assetRel);
            var types = ParseIntList(doc.Lines, "Types", 2);
            var ids = ParseListField(doc.Lines, "Ids", 2).Select(v => v as string ?? (v is List<string> l ? string.Join(" ", l) : "")).ToList();
            var modeRefs = ParseRefList(doc.Lines, "Modes", 2);
            var groupRefs = ParseRefList(doc.Lines, "Groups", 2);
            var modes = modeRefs.Select(r => ParseModeDoc(docsById, r, pathPrefix)).ToList();
            var groups = new List<MenuContainer>();
            foreach (var gref in groupRefs) {
                if (!docsById.TryGetValue(gref.FileId, out var gd)) {
                    groups.Add(new MenuContainer { Missing = gref.FileId, Path = new List<string>(pathPrefix) });
                    continue;
                }
                var display = FieldScalar(gd.Lines, "DisplayName", 2) ?? "";
                var childPath = new List<string>(pathPrefix) { display.Length > 0 ? display : gref.FileId };
                var child = ParseMenuContainer(project, assetRel, gd, childPath);
                groups.Add(new MenuContainer {
                    FileId = gref.FileId,
                    Display = display,
                    Path = new List<string>(pathPrefix),
                    Types = child.Types,
                    Ids = child.Ids,
                    ModeRefs = child.ModeRefs,
                    GroupRefs = child.GroupRefs,
                    Modes = child.Modes,
                    Groups = child.Groups,
                    RawTypes = child.RawTypes,
                    RawIds = child.RawIds,
                    RawModes = child.RawModes,
                    RawGroups = child.RawGroups,
                });
            }
            return new MenuContainer {
                Name = FieldScalar(doc.Lines, "m_Name", 2) ?? "",
                Types = types,
                Ids = ids,
                ModeRefs = modeRefs,
                GroupRefs = groupRefs,
                Modes = modes,
                Groups = groups,
                RawTypes = types.Count,
                RawIds = ids.Count,
                RawModes = modeRefs.Count,
                RawGroups = groupRefs.Count,
            };
        }

        static List<ModeInfo> FlattenModes(MenuContainer info) {
            var output = new List<ModeInfo>();
            if (info == null) return output;
            output.AddRange(info.Modes);
            foreach (var g in info.Groups) output.AddRange(FlattenModes(g));
            return output;
        }

        static List<MenuContainer> FlattenGroups(MenuContainer info) {
            var output = new List<MenuContainer>();
            if (info == null) return output;
            output.AddRange(info.Groups);
            foreach (var g in info.Groups) output.AddRange(FlattenGroups(g));
            return output;
        }

        static string ModeDisplay(ModeInfo m) => !string.IsNullOrEmpty(m.Display) ? m.Display : "<missing:" + m.Missing + ">";

        static string SummarizeList(MenuContainer info) {
            if (info == null) return "missing subasset";
            var detail = "Types=" + info.RawTypes + " Ids=" + info.RawIds + " Modes=" + info.RawModes + " Groups=" + info.RawGroups;
            var modeNames = FlattenModes(info).Select(ModeDisplay).ToList();
            var groupNames = FlattenGroups(info).Select(g => !string.IsNullOrEmpty(g.Display) ? g.Display : "<missing:" + g.Missing + ">").ToList();
            if (modeNames.Count > 0) detail += " modes=" + PyListRepr(modeNames);
            if (groupNames.Count > 0) detail += " groups=" + PyListRepr(groupNames);
            return detail;
        }

        static bool ListHasEntries(MenuContainer info) {
            if (info == null) return false;
            return info.Ids.Count > 0 || info.Types.Count > 0 || FlattenModes(info).Count > 0 || FlattenGroups(info).Count > 0;
        }

        static void ValidateMenuContainer(Report report, string label, MenuContainer info, string assetRel, List<string> pathPrefix = null) {
            pathPrefix = pathPrefix ?? new List<string>();
            var labelPath = label + (pathPrefix.Count > 0 ? "/" + string.Join("/", pathPrefix) : "");
            if (info == null) {
                report.Fail("menu." + label + ".subasset", labelPath + " subasset missing", assetRel, "SerializableMenu." + label);
                return;
            }
            var problems = new List<string>();
            if (info.RawTypes != info.RawIds) problems.Add("Types(" + info.RawTypes + ") != Ids(" + info.RawIds + ")");
            if (info.RawModes + info.RawGroups != info.RawIds) problems.Add("Modes(" + info.RawModes + ")+Groups(" + info.RawGroups + ") != Ids(" + info.RawIds + ")");
            if (info.Types.Count > 0) {
                var nMode = info.Types.Count(t => t == 0);
                var nGroup = info.Types.Count(t => t == 1);
                var unknown = info.Types.Where(t => t != 0 && t != 1).Take(6).ToList();
                if (unknown.Count > 0) problems.Add("unknown MenuItemType values [" + string.Join(", ", unknown) + "]");
                if (nMode != info.RawModes || nGroup != info.RawGroups)
                    problems.Add("Types enum counts (Mode=" + nMode + ", Group=" + nGroup + ") != Modes/Groups(" + info.RawModes + "/" + info.RawGroups + ")");
            }
            var raw = "{'types': " + info.RawTypes + ", 'ids': " + info.RawIds + ", 'modes': " + info.RawModes + ", 'groups': " + info.RawGroups + "}";
            if (problems.Count > 0) report.Fail("menu." + label + ".structure", labelPath + " inconsistent: [" + string.Join(", ", problems) + "] raw=" + raw, assetRel, "SerializableMenu." + label);
            else report.Passed("menu." + label + ".structure", labelPath + " list consistent: " + raw, assetRel, "SerializableMenu." + label);
            foreach (var m in info.Modes) {
                if (!string.IsNullOrEmpty(m.Missing)) report.Fail("menu." + label + ".mode", labelPath + " mode ref fileID " + m.Missing + " missing from asset", assetRel, "Modes");
                else if (!m.HasAnimation) report.Warn("menu." + label + ".animation", labelPath + " mode '" + (!string.IsNullOrEmpty(m.Display) ? m.Display : m.FileId) + "' has no animation GUID on mode/branches", assetRel, "SerializableMode.Animation/Branches");
            }
            foreach (var g in info.Groups) {
                if (!string.IsNullOrEmpty(g.Missing)) report.Fail("menu." + label + ".group", labelPath + " group ref fileID " + g.Missing + " missing from asset", assetRel, "Groups");
                else ValidateMenuContainer(report, label, g, assetRel, new List<string>(pathPrefix) { !string.IsNullOrEmpty(g.Display) ? g.Display : g.FileId });
            }
        }

        static string NormalizeName(string s) => Regex.Replace((s ?? "").Trim(), @"\s+", " ").ToLowerInvariant();

        sealed class ExmenuControl {
            public string Name = "";
            public string Type = "";
            public string Parameter = "";
            public string Submenu = "0";
        }

        sealed class ExmenuInfo {
            public bool RootFound;
            public string RootId = "";
            public string RootName = "";
            public List<KeyValuePair<List<string>, ExmenuControl>> Controls = new List<KeyValuePair<List<string>, ExmenuControl>>();
            public HashSet<string> ParameterNames = new HashSet<string>();
            public List<string> Names = new List<string>();
            public Dictionary<string, List<ExmenuControl>> ControlsByDoc = new Dictionary<string, List<ExmenuControl>>();
            public List<string> Dangling = new List<string>();
            public List<string> UnreachableDocs = new List<string>();
        }

        static ExmenuInfo ParseExmenu(UnityProject project, string relPath) {
            var docs = project.Docs(relPath);
            var byId = new Dictionary<string, Doc>();
            foreach (var d in docs) if (!byId.ContainsKey(d.FileId)) byId[d.FileId] = d;
            var rootId = project.MetaMainFileId(relPath);
            var controlsByDoc = new Dictionary<string, List<ExmenuControl>>();
            foreach (var d in docs) {
                var rawItems = ParseListField(d.Lines, "controls", 2);
                if (rawItems.Count == 0 && GetBlock(d.Lines, "controls", 2).Item1 == null) continue;
                var ctrls = new List<ExmenuControl>();
                foreach (var raw in rawItems) {
                    if (!(raw is List<string>)) continue;
                    var name = ItemField(raw, "name", 4) ?? "";
                    var ctype = ItemField(raw, "type", 4) ?? "";
                    var paramGot = ItemFieldBlock(raw, "parameter", 4);
                    var pname = "";
                    if (paramGot.Item1 != null && paramGot.Item1.Length > 0) {
                        var m = Regex.Match(paramGot.Item1, @"name:\s*([^,}]+)");
                        if (m.Success) pname = ParseScalar(m.Groups[1].Value);
                    } else if (paramGot.Item2.Count > 0) {
                        pname = NestedScalar(paramGot.Item2, "name");
                    }
                    var sub = ParseRef(ItemField(raw, "subMenu", 4));
                    ctrls.Add(new ExmenuControl { Name = name, Type = ctype, Parameter = pname, Submenu = sub != null ? sub.FileId : "0" });
                }
                controlsByDoc[d.FileId] = ctrls;
            }
            if (rootId == null || !byId.ContainsKey(rootId)) {
                var referenced = new HashSet<string>();
                foreach (var ctrls in controlsByDoc.Values) {
                    foreach (var c in ctrls) {
                        if (c.Submenu != "" && c.Submenu != "0") referenced.Add(c.Submenu);
                    }
                }
                var candidates = docs.Where(d => controlsByDoc.ContainsKey(d.FileId) && !referenced.Contains(d.FileId)).ToList();
                if (candidates.Count > 0) rootId = candidates[0].FileId;
                else rootId = controlsByDoc.Keys.FirstOrDefault();
            }
            if (rootId == null || !byId.ContainsKey(rootId)) {
                return new ExmenuInfo { RootFound = false };
            }
            var allControls = new List<KeyValuePair<List<string>, ExmenuControl>>();
            var visited = new HashSet<string>();
            var dangling = new List<string>();
            void Walk(string docId, List<string> trail) {
                if (visited.Contains(docId)) return;
                visited.Add(docId);
                Doc doc;
                byId.TryGetValue(docId, out doc);
                var menuName = (doc != null ? FieldScalar(doc.Lines, "m_Name", 2) : null) ?? docId;
                if (menuName.Length == 0) menuName = docId;
                if (controlsByDoc.TryGetValue(docId, out var ctrls)) {
                    foreach (var c in ctrls) {
                        allControls.Add(new KeyValuePair<List<string>, ExmenuControl>(new List<string>(trail) { menuName }, c));
                        var sub = c.Submenu;
                        if (sub != "" && sub != "0") {
                            if (!byId.ContainsKey(sub)) dangling.Add(menuName + "/" + c.Name + " -> fileID " + sub);
                            else Walk(sub, new List<string>(trail) { menuName, c.Name });
                        }
                    }
                }
            }
            Walk(rootId, new List<string>());
            var info = new ExmenuInfo {
                RootFound = true,
                RootId = rootId,
                RootName = FieldScalar(byId[rootId].Lines, "m_Name", 2) ?? "",
                Controls = allControls,
                Dangling = dangling,
            };
            foreach (var pair in allControls) {
                if (!string.IsNullOrEmpty(pair.Value.Parameter)) info.ParameterNames.Add(pair.Value.Parameter);
                if (!string.IsNullOrEmpty(pair.Value.Name)) info.Names.Add(pair.Value.Name);
            }
            info.ControlsByDoc = controlsByDoc;
            info.Names = info.Names.Distinct().ToList();
            var allDocsWithControls = new HashSet<string>(controlsByDoc.Keys);
            info.UnreachableDocs = allDocsWithControls.Where(id => !visited.Contains(id)).ToList();
            return info;
        }

        sealed class FxInfo {
            public bool ControllerFound;
            public string ControllerFileId = "";
            public HashSet<string> Parameters = new HashSet<string>();
            public List<string> ParameterList = new List<string>();
            public int WdOn, WdOff, States, Layers;
            public HashSet<string> ConditionEvents = new HashSet<string>();
            public HashSet<string> StateParamRefs = new HashSet<string>();
        }

        static readonly string[] StateParamKeys = { "m_SpeedParameter", "m_MirrorParameter", "m_CycleOffsetParameter", "m_TimeParameter" };

        static FxInfo ParseFx(UnityProject project, string relPath) {
            var docs = project.Docs(relPath);
            Doc controller = null;
            foreach (var d in docs) {
                if ((d.TypeName == "AnimatorController" || d.ClassId == 91) && GetBlock(d.Lines, "m_AnimatorParameters", 2).Item1 != null) {
                    controller = d;
                    break;
                }
            }
            if (controller == null) return new FxInfo { ControllerFound = false };
            var info = new FxInfo { ControllerFound = true, ControllerFileId = controller.FileId };
            foreach (var item in ParseListField(controller.Lines, "m_AnimatorParameters", 2)) {
                if (item is List<string>) {
                    var name = ItemField(item, "m_Name", 4);
                    if (!string.IsNullOrEmpty(name)) {
                        info.ParameterList.Add(name);
                        info.Parameters.Add(name);
                    }
                }
            }
            foreach (var d in docs) {
                if (d.TypeName == "AnimatorState" || d.ClassId == 1102) {
                    info.States++;
                    var wd = FieldScalar(d.Lines, "m_WriteDefaultValues", 2);
                    if (wd == "0") info.WdOff++;
                    else if (wd == "1") info.WdOn++;
                }
                foreach (var line in d.Lines) {
                    var m = Regex.Match(line, @"^\s*m_ConditionEvent:\s*(.+?)\s*$");
                    if (m.Success) {
                        var v = ParseScalar(m.Groups[1].Value);
                        if (v.Length > 0) info.ConditionEvents.Add(v);
                    }
                    foreach (var key in StateParamKeys) {
                        m = Regex.Match(line, @"^\s*" + key + @":\s*(.+?)\s*$");
                        if (m.Success) {
                            var v = ParseScalar(m.Groups[1].Value);
                            if (v.Length > 0) info.StateParamRefs.Add(v);
                        }
                    }
                }
            }
            info.Layers = ParseListField(controller.Lines, "m_AnimatorLayers", 2).Count;
            return info;
        }

        sealed class SourceFxGestureInfo {
            public int TransitionCount;
            public List<string> Controllers = new List<string>();
        }

        static bool IsVrcAvatarDescriptorDoc(UnityProject project, Doc doc) {
            if (doc == null || doc.Stripped) return false;
            if (doc.TypeName != "MonoBehaviour" && doc.ClassId != 114) return false;
            var scriptRef = ParseRef(FieldScalar(doc.Lines, "m_Script", 2));
            if (scriptRef != null && string.Equals(scriptRef.Guid, VrcAvatarDescriptorGuid, StringComparison.OrdinalIgnoreCase))
                return true;
            var script = project.ScriptName(doc).ToLowerInvariant();
            return script == "vrcsdk3a.dll" || script == "vrcavatardescriptor.cs";
        }

        static List<KeyValuePair<string, Doc>> FindVrcAvatarDescriptorDocs(
            UnityProject project, string avatarRel, List<KeyValuePair<string, Doc>> graph,
            Dictionary<string, Ref> fieldOverrides) {
            var output = new List<KeyValuePair<string, Doc>>();
            var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            void Add(string path, Doc doc) {
                if (doc == null) return;
                var key = (path ?? "") + "#" + doc.FileId;
                if (!seen.Add(key)) return;
                output.Add(new KeyValuePair<string, Doc>(path ?? "", doc));
            }
            foreach (var pair in graph)
                if (IsVrcAvatarDescriptorDoc(project, pair.Value)) Add(pair.Key, pair.Value);
            if (output.Count > 0) return output;
            foreach (var pair in ComponentDocs(project, graph, "RestorationCheckpoint.cs")) {
                var reference = ComponentFieldRef(fieldOverrides, pair.Key, pair.Value, "TargetAvatar");
                if (reference == null || string.IsNullOrEmpty(reference.FileId) || reference.FileId == "0") continue;
                if (!string.IsNullOrEmpty(reference.Guid)) {
                    var resolvedPath = project.ResolveGuid(reference.Guid);
                    if (string.IsNullOrEmpty(resolvedPath) || !project.Exists(resolvedPath)) continue;
                    if (resolvedPath.EndsWith(".prefab", StringComparison.OrdinalIgnoreCase)) {
                        foreach (var chainPath in project.PrefabSourceChain(resolvedPath).Item1) {
                            var docs = project.DocsById(chainPath);
                            if (docs.TryGetValue(reference.FileId, out var found)) Add(chainPath, found);
                        }
                    } else {
                        var docs = project.DocsById(resolvedPath);
                        if (docs.TryGetValue(reference.FileId, out var found)) Add(resolvedPath, found);
                    }
                    continue;
                }
                var resolved = ResolvePrefabFileId(project, avatarRel, pair.Key, reference.FileId, graph);
                if (resolved.Doc != null) Add(resolved.Prefab ?? avatarRel, resolved.Doc);
            }
            return output;
        }

        static bool IsUnityTruthy(string value) {
            var v = ParseScalar(value ?? "").Trim().ToLowerInvariant();
            if (v == "1" || v == "true") return true;
            if (v == "0" || v == "false" || v.Length == 0) return false;
            int n;
            return int.TryParse(v, NumberStyles.Integer, CultureInfo.InvariantCulture, out n) && n != 0;
        }

        static bool HasSourceFxGestureEqualsCondition(Doc transition) {
            foreach (var item in ParseListField(transition.Lines, "m_Conditions", 2)) {
                if (!(item is List<string> lines)) continue;
                var modeText = (ItemField(lines, "m_ConditionMode", 4) ?? "").Trim();
                int mode;
                if (!int.TryParse(modeText, NumberStyles.Integer, CultureInfo.InvariantCulture, out mode) || mode != 6)
                    continue;
                var eventName = (ItemField(lines, "m_ConditionEvent", 4) ?? "").Trim();
                if (eventName != "GestureLeft" && eventName != "GestureRight") continue;
                var thresholdText = (ItemField(lines, "m_EventTreshold", 4) ??
                                     ItemField(lines, "m_EventThreshold", 4) ?? "").Trim();
                double threshold;
                if (!double.TryParse(thresholdText, NumberStyles.Float, CultureInfo.InvariantCulture, out threshold))
                    continue;
                if (double.IsNaN(threshold) || double.IsInfinity(threshold)) continue;
                if (threshold < 0.0 || threshold > 7.0) continue;
                if (Math.Abs(threshold - Math.Round(threshold)) > 0.0001) continue;
                return true;
            }
            return false;
        }

        static bool ClipDocHasNonVisemeFaceCurve(Doc clipDoc, HashSet<string> visemeNames) {
            if (clipDoc == null) return false;
            foreach (var key in new[] { "m_EditorCurves", "m_FloatCurves" }) {
                foreach (var item in ParseListField(clipDoc.Lines, key, 2)) {
                    if (!(item is List<string> lines)) continue;
                    var attribute = (ItemField(lines, "attribute", 4) ?? "").Trim();
                    if (!attribute.StartsWith("blendShape.", StringComparison.Ordinal)) continue;
                    var shape = attribute.Substring("blendShape.".Length).Trim();
                    if (shape.Length == 0) continue;
                    if (shape.StartsWith("vrc.v_", StringComparison.OrdinalIgnoreCase)) continue;
                    if (visemeNames != null && visemeNames.Contains(shape)) continue;
                    return true;
                }
            }
            return false;
        }

        static bool AnimationAssetHasNonVisemeFaceCurve(
            UnityProject project, string assetPath, HashSet<string> visemeNames) {
            foreach (var doc in project.Docs(assetPath)) {
                if (doc.ClassId == 74 || doc.TypeName == "AnimationClip") {
                    if (ClipDocHasNonVisemeFaceCurve(doc, visemeNames)) return true;
                }
            }
            return false;
        }

        static bool MotionRefHasNonVisemeFaceCurve(
            UnityProject project, Dictionary<string, Doc> controllerDocsById, Ref motionRef,
            HashSet<string> visemeNames, HashSet<string> visitedMotionRefs, int depth = 0) {
            if (motionRef == null || depth > 16) return false;
            var key = (motionRef.Guid ?? "") + "|" + (motionRef.FileId ?? "");
            if (!visitedMotionRefs.Add(key)) return false;
            if (!string.IsNullOrEmpty(motionRef.Guid)) {
                var assetPath = project.ResolveGuid(motionRef.Guid);
                if (string.IsNullOrEmpty(assetPath) || !project.Exists(assetPath)) return false;
                if (assetPath.EndsWith(".anim", StringComparison.OrdinalIgnoreCase))
                    return AnimationAssetHasNonVisemeFaceCurve(project, assetPath, visemeNames);
                return false;
            }
            if (string.IsNullOrEmpty(motionRef.FileId) || motionRef.FileId == "0") return false;
            Doc motionDoc;
            if (controllerDocsById == null || !controllerDocsById.TryGetValue(motionRef.FileId, out motionDoc))
                return false;
            if (motionDoc.ClassId == 206 || motionDoc.TypeName == "BlendTree") {
                var childMotions = new List<Ref>();
                foreach (var child in ParseListField(motionDoc.Lines, "m_Childs", 2)) {
                    if (!(child is List<string> childLines)) continue;
                    var childRef = ParseRef(ItemField(childLines, "m_Motion", 4));
                    if (childRef != null) childMotions.Add(childRef);
                }
                if (childMotions.Count == 0) return false;
                var picked = new List<Ref> { childMotions[0] };
                if (childMotions.Count > 1) picked.Add(childMotions[childMotions.Count - 1]);
                foreach (var childRef in picked) {
                    if (MotionRefHasNonVisemeFaceCurve(
                            project, controllerDocsById, childRef, visemeNames, visitedMotionRefs, depth + 1))
                        return true;
                }
                return false;
            }
            if (motionDoc.ClassId == 74 || motionDoc.TypeName == "AnimationClip")
                return ClipDocHasNonVisemeFaceCurve(motionDoc, visemeNames);
            return false;
        }

        // Item 300: precheck-side detection of source FX face-motion gesture
        // transitions. It intentionally reads Unity YAML without UnityEngine so
        // Neutral-only output can be rejected before upload when source gestures
        // should have been imported by Face Emo 1.7.0.
        static SourceFxGestureInfo ParseSourceFaceMotionGestureTransitions(
            UnityProject project, string avatarRel, List<KeyValuePair<string, Doc>> graph,
            Dictionary<string, Ref> fieldOverrides) {
            var info = new SourceFxGestureInfo();
            var descriptors = FindVrcAvatarDescriptorDocs(project, avatarRel, graph, fieldOverrides);
            if (descriptors.Count == 0) return info;
            var visemeNames = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var controllerPaths = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var pair in descriptors) {
                var doc = pair.Value;
                foreach (var item in ParseListField(doc.Lines, "VisemeBlendShapes", 2)) {
                    var name = item as string;
                    if (!string.IsNullOrWhiteSpace(name)) visemeNames.Add(name.Trim());
                }
                foreach (var item in ParseListField(doc.Lines, "baseAnimationLayers", 2)) {
                    if (!(item is List<string> lines)) continue;
                    var typeText = (ItemField(lines, "type", 4) ?? "").Trim();
                    int layerType;
                    if (!int.TryParse(typeText, NumberStyles.Integer, CultureInfo.InvariantCulture, out layerType) ||
                        layerType != 5) continue;
                    var controllerRef = ParseRef(ItemField(lines, "animatorController", 4));
                    if (controllerRef == null || string.IsNullOrEmpty(controllerRef.Guid)) continue;
                    var controllerPath = project.ResolveGuid(controllerRef.Guid);
                    if (string.IsNullOrEmpty(controllerPath) ||
                        !controllerPath.EndsWith(".controller", StringComparison.OrdinalIgnoreCase) ||
                        !project.Exists(controllerPath)) continue;
                    controllerPaths.Add(controllerPath);
                }
            }
            foreach (var controllerPath in controllerPaths.OrderBy(p => p, StringComparer.Ordinal)) {
                info.Controllers.Add(controllerPath);
                var docs = project.Docs(controllerPath);
                var byId = new Dictionary<string, Doc>();
                foreach (var d in docs) if (!byId.ContainsKey(d.FileId)) byId[d.FileId] = d;
                foreach (var transition in docs) {
                    if (transition.ClassId != 1101 && transition.ClassId != 1109 &&
                        transition.TypeName != "AnimatorStateTransition" && transition.TypeName != "AnimatorTransition")
                        continue;
                    if (IsUnityTruthy(FieldScalar(transition.Lines, "m_Mute", 2))) continue;
                    var dstRef = ParseRef(FieldScalar(transition.Lines, "m_DstState", 2));
                    if (dstRef == null || string.IsNullOrEmpty(dstRef.FileId) || dstRef.FileId == "0") continue;
                    Doc stateDoc;
                    if (!byId.TryGetValue(dstRef.FileId, out stateDoc)) continue;
                    if (stateDoc.ClassId != 1102 && stateDoc.TypeName != "AnimatorState") continue;
                    if (!HasSourceFxGestureEqualsCondition(transition)) continue;
                    var motionRef = ParseRef(FieldScalar(stateDoc.Lines, "m_Motion", 2));
                    if (!MotionRefHasNonVisemeFaceCurve(
                            project, byId, motionRef, visemeNames, new HashSet<string>())) continue;
                    info.TransitionCount++;
                }
            }
            return info;
        }

        static string ResolveExplicitRootGameObjectId(UnityProject project, string relPath) {
            if (string.IsNullOrEmpty(relPath) || !project.Exists(relPath)) return "";
            var docs = project.Docs(relPath);
            foreach (var d in docs) {
                if (d.TypeName != "Transform") continue;
                var father = ParseRef(FieldScalar(d.Lines, "m_Father", 2));
                var go = ParseRef(FieldScalar(d.Lines, "m_GameObject", 2));
                if ((father == null || father.FileId == "" || father.FileId == "0") && go != null && go.FileId != "0") return go.FileId;
            }
            return "";
        }

        // Resolves the saved prefab/variant root GameObject name without Unity.
        // Root PrefabInstances apply an m_Name modification override; otherwise the
        // source prefab chain is walked until an explicit root GameObject is found.
        static string ResolvePrefabRootName(UnityProject project, string relPath, int maxDepth = 32) {
            var seen = new HashSet<string>();
            var current = relPath ?? "";
            for (var depth = 0; depth < maxDepth && !string.IsNullOrEmpty(current) && !seen.Contains(current); depth++) {
                if (!project.Exists(current)) return "";
                seen.Add(current);
                var rootRecords = project.PrefabInstanceRecords(current).Where(r => r.Root).ToList();
                if (rootRecords.Count > 0) {
                    var record = rootRecords[0];
                    var source = project.ResolveGuid(record.Ref.Guid);
                    Doc rootDoc = null;
                    foreach (var d in project.Docs(current)) {
                        if (d.TypeName == "PrefabInstance" && d.FileId == record.FileId) { rootDoc = d; break; }
                    }
                    if (rootDoc != null) {
                        var sourceRootId = ResolveExplicitRootGameObjectId(project, source);
                        var modBlock = GetBlock(rootDoc.Lines, "m_Modification", 2).Item2;
                        foreach (var item in ParseListField(modBlock, "m_Modifications", 4)) {
                            if (!(item is List<string>)) continue;
                            var prop = ItemField(item, "propertyPath", 6) ?? "";
                            if (!string.Equals(prop, "m_Name", StringComparison.Ordinal)) continue;
                            var target = ParseRef(ItemField(item, "target", 6) ?? "");
                            if (sourceRootId.Length > 0 && (target == null || target.FileId != sourceRootId)) continue;
                            if (sourceRootId.Length == 0 && target != null && !string.IsNullOrEmpty(target.Guid) &&
                                !string.Equals(target.Guid, record.Ref.Guid, StringComparison.OrdinalIgnoreCase)) continue;
                            var value = ItemField(item, "value", 6) ?? "";
                            if (value.Length > 0) return value;
                        }
                    }
                    if (string.IsNullOrEmpty(source) || !project.Exists(source)) return "";
                    current = source;
                    continue;
                }
                var docs = project.Docs(current);
                var rootGoId = ResolveExplicitRootGameObjectId(project, current);
                if (rootGoId.Length > 0) {
                    foreach (var d in docs) {
                        if (d.FileId == rootGoId && (d.TypeName == "GameObject" || d.ClassId == 1))
                            return FieldScalar(d.Lines, "m_Name", 2) ?? "";
                    }
                }
                var gameObjects = docs.Where(d => (d.TypeName == "GameObject" || d.ClassId == 1) && !d.Stripped).ToList();
                if (gameObjects.Count == 1) return FieldScalar(gameObjects[0].Lines, "m_Name", 2) ?? "";
                return "";
            }
            return "";
        }

        static List<KeyValuePair<string, Doc>> PrefabGraph(UnityProject project, string relPath, int maxDepth = 5, int maxDocs = 20000) {
            var output = new List<KeyValuePair<string, Doc>>();
            var visited = new HashSet<string>();
            void Walk(string path, int depth) {
                if (visited.Contains(path) || depth > maxDepth || !project.Exists(path)) return;
                visited.Add(path);
                if (output.Count > maxDocs) return;
                foreach (var d in project.Docs(path)) output.Add(new KeyValuePair<string, Doc>(path, d));
                foreach (var reference in project.PrefabInstances(path)) {
                    var child = project.ResolveGuid(reference.Guid);
                    if (!string.IsNullOrEmpty(child) && child.ToLowerInvariant().EndsWith(".prefab", StringComparison.Ordinal)) Walk(child, depth + 1);
                }
            }
            Walk(relPath, 0);
            return output;
        }

        sealed class ResolvedFileId {
            public Doc Doc;
            public string Prefab;
            public string Where = "";
            public List<string> AvatarChain = new List<string>();
            public List<string> Searched = new List<string>();
            public List<string> Notes = new List<string>();
        }

        static ResolvedFileId ResolvePrefabFileId(UnityProject project, string avatarRel, string componentPrefab, string fileId, List<KeyValuePair<string, Doc>> graph) {
            var chains = new Dictionary<string, List<string>>();
            var notes = new List<string>();
            var ordered = new List<string>();
            void AddChain(string relPath) {
                var got = project.PrefabSourceChain(relPath);
                chains[relPath] = got.Item1;
                foreach (var note in got.Item2) if (!notes.Contains(note)) notes.Add(note);
                foreach (var prefab in got.Item1) if (!ordered.Contains(prefab)) ordered.Add(prefab);
            }
            var starts = new List<string>();
            foreach (var start in new[] { avatarRel, componentPrefab }) {
                if (!string.IsNullOrEmpty(start) && !starts.Contains(start)) starts.Add(start);
            }
            foreach (var start in starts) AddChain(start);
            foreach (var pair in graph) {
                var path = pair.Key;
                if (!ordered.Contains(path) && path.ToLowerInvariant().EndsWith(".prefab", StringComparison.Ordinal) && !starts.Contains(path)) ordered.Add(path);
            }
            foreach (var prefab in ordered) {
                var docsById = project.DocsById(prefab);
                if (!docsById.TryGetValue(fileId, out var targetDoc)) continue;
                var avatarChain = chains.TryGetValue(avatarRel, out var ac) ? ac : new List<string>();
                var componentChain = !string.IsNullOrEmpty(componentPrefab) && chains.TryGetValue(componentPrefab, out var cc) ? cc : new List<string>();
                string where;
                if (prefab == avatarRel) {
                    where = "in checked prefab " + avatarRel;
                } else if (avatarChain.Count > 1 && avatarChain.Skip(1).Contains(prefab)) {
                    var depth = avatarChain.IndexOf(prefab);
                    where = "in parent prefab " + prefab + " (prefab parent chain depth " + depth + " from checked variant " + avatarRel + ")";
                } else if (!string.IsNullOrEmpty(componentPrefab) && prefab == componentPrefab) {
                    where = "in component prefab " + prefab + " (component defined in " + componentPrefab + "; checked avatar " + avatarRel + ")";
                } else if (componentChain.Contains(prefab)) {
                    where = "in component prefab parent " + prefab + " (component defined in " + componentPrefab + "; checked avatar " + avatarRel + ")";
                } else {
                    where = "in nested/related prefab " + prefab + " (component defined in " + (string.IsNullOrEmpty(componentPrefab) ? avatarRel : componentPrefab) + "; checked avatar " + avatarRel + ")";
                }
                return new ResolvedFileId {
                    Doc = targetDoc,
                    Prefab = prefab,
                    Where = where,
                    AvatarChain = avatarChain,
                    Searched = ordered,
                    Notes = notes,
                };
            }
            return new ResolvedFileId {
                AvatarChain = chains.TryGetValue(avatarRel, out var chain2) ? chain2 : new List<string>(),
                Searched = ordered,
                Notes = notes,
            };
        }

        static List<KeyValuePair<string, Doc>> ComponentDocs(UnityProject project, List<KeyValuePair<string, Doc>> graph, string scriptBasename) {
            var basename = scriptBasename.ToLowerInvariant();
            var output = new List<KeyValuePair<string, Doc>>();
            foreach (var pair in graph) {
                var d = pair.Value;
                if (d.TypeName != "MonoBehaviour" && d.ClassId != 114) continue;
                if (d.Stripped) continue;
                if (project.ScriptName(d).ToLowerInvariant() == basename) output.Add(pair);
            }
            return output;
        }

        // Item 234: prefab Variants store overridden component references (for
        // example FaceEmoLauncherComponent.AV3Setting pointing at a selection-owned
        // FaceEmoProject copy) as PrefabInstance.m_Modifications instead of editing
        // the base prefab. Resolve those object-reference overrides so the checks
        // inspect the effective saved variant, not the unmodified source prefab.
        static Dictionary<string, Ref> BuildPrefabFieldOverrides(UnityProject project, List<KeyValuePair<string, Doc>> graph) {
            var overrides = new Dictionary<string, Ref>(StringComparer.Ordinal);
            var graphPaths = new HashSet<string>(graph.Select(pair => pair.Key), StringComparer.Ordinal);
            foreach (var pair in graph) {
                var doc = pair.Value;
                if (doc.TypeName != "PrefabInstance" && doc.ClassId != 1001) continue;
                var sourceRef = ParseRef(FieldScalar(doc.Lines, "m_SourcePrefab", 2));
                if (sourceRef == null || string.IsNullOrEmpty(sourceRef.Guid)) continue;
                var sourcePath = project.ResolveGuid(sourceRef.Guid);
                var modBlock = GetBlock(doc.Lines, "m_Modification", 2).Item2;
                foreach (var item in ParseListField(modBlock, "m_Modifications", 4)) {
                    if (!(item is List<string>)) continue;
                    var prop = ItemField(item, "propertyPath", 6) ?? "";
                    if (prop.Length == 0 || prop.Contains(".")) continue;
                    var objectRefText = ItemField(item, "objectReference", 6);
                    if (objectRefText == null) continue;
                    var target = ParseRef(ItemField(item, "target", 6) ?? "");
                    if (target == null || string.IsNullOrEmpty(target.FileId)) continue;
                    var targetPath = !string.IsNullOrEmpty(target.Guid) ? project.ResolveGuid(target.Guid) : null;
                    if (string.IsNullOrEmpty(targetPath)) targetPath = sourcePath;
                    string resolvedPath = null;
                    if (!string.IsNullOrEmpty(targetPath) && graphPaths.Contains(targetPath) &&
                        project.Docs(targetPath).Any(d => d.FileId == target.FileId)) {
                        resolvedPath = targetPath;
                    }
                    if (resolvedPath == null && !string.IsNullOrEmpty(sourcePath)) {
                        foreach (var candidate in project.PrefabSourceChain(sourcePath).Item1) {
                            if (graphPaths.Contains(candidate) && project.Docs(candidate).Any(d => d.FileId == target.FileId)) {
                                resolvedPath = candidate;
                                break;
                            }
                        }
                    }
                    if (resolvedPath == null) {
                        var matches = graph.Where(p => p.Value.FileId == target.FileId).Select(p => p.Key).Distinct().ToList();
                        if (matches.Count == 1) resolvedPath = matches[0];
                    }
                    if (resolvedPath == null) continue;
                    var replacement = ParseRef(objectRefText);
                    if (replacement == null) continue;
                    overrides[resolvedPath + "|" + target.FileId + "|" + prop] = replacement;
                }
            }
            return overrides;
        }

        static Ref ComponentFieldRef(Dictionary<string, Ref> overrides, string path, Doc doc, string field) {
            if (overrides != null && overrides.TryGetValue(path + "|" + doc.FileId + "|" + field, out var overridden))
                return overridden;
            return ParseRef(FieldScalar(doc.Lines, field, 2));
        }

        sealed class MaParamsInfo {
            public HashSet<string> Names = new HashSet<string>();
            public List<Dictionary<string, string>> Entries = new List<Dictionary<string, string>>();
            public List<KeyValuePair<string, Doc>> Sources = new List<KeyValuePair<string, Doc>>();
        }

        static MaParamsInfo CollectMaParameters(UnityProject project, List<KeyValuePair<string, Doc>> docs) {
            var info = new MaParamsInfo();
            foreach (var pair in docs) {
                var d = pair.Value;
                if (d.Stripped) continue;
                if (project.ScriptName(d).ToLowerInvariant() != "modularavatarparameters.cs") continue;
                info.Sources.Add(pair);
                foreach (var item in ParseListField(d.Lines, "parameters", 2)) {
                    if (!(item is List<string>)) continue;
                    var nop = ItemField(item, "nameOrPrefix", 4) ?? "";
                    var remap = ItemField(item, "remapTo", 4) ?? "";
                    if (nop.Length > 0) {
                        info.Names.Add(nop);
                        info.Entries.Add(new Dictionary<string, string> { { "nameOrPrefix", nop }, { "remapTo", remap } });
                    }
                    if (remap.Length > 0) info.Names.Add(remap);
                }
            }
            return info;
        }

        static Tuple<string, List<string>> DiscoverAvatarPrefab(UnityProject project) {
            var candidates = new List<string>();
            var assets = Path.Combine(project.Root, "Assets");
            if (!Directory.Exists(assets)) return Tuple.Create<string, List<string>>(null, candidates);
            foreach (var p in Directory.GetFiles(assets, "*.prefab", SearchOption.AllDirectories)) {
                var rel = project.Rel(p);
                if (("/" + rel).Contains("/Suzuryg/FaceEmo/Prefabs/")) continue;
                try {
                    foreach (var d in project.Docs(rel)) {
                        if (d.Stripped || (d.TypeName != "MonoBehaviour" && d.ClassId != 114)) continue;
                        if (project.ScriptName(d).ToLowerInvariant() == "faceemolaunchercomponent.cs") {
                            candidates.Add(rel);
                            break;
                        }
                    }
                } catch {
                }
            }
            candidates = candidates.OrderByDescending(r => File.GetLastWriteTimeUtc(project.FullPath(r))).ThenBy(r => r, StringComparer.Ordinal).ToList();
            return Tuple.Create(candidates.Count > 0 ? candidates[0] : null, candidates);
        }

        static Report BuildReport(UnityProject project, FaceEmoPrecheckOptions options) {
            var report = new Report();
            report.Info("project", "Unity project: " + project.Root);

            var avatarRel = options.AvatarPrefab ?? "";
            var candidates = new List<string>();
            if (avatarRel.Length > 0) {
                avatarRel = avatarRel.Replace('\\', '/');
                if (!avatarRel.StartsWith("Assets/", StringComparison.Ordinal)) {
                    if (File.Exists(Path.Combine(project.Root, avatarRel))) avatarRel = project.Rel(avatarRel);
                }
                if (!project.Exists(avatarRel)) {
                    throw new PrecheckError("avatar prefab does not exist: " + avatarRel);
                }
            } else {
                if (!string.IsNullOrEmpty(options.SelectionId)) {
                    var guess = "Assets/KaihenFactory/Prefabs/" + options.SelectionId + ".prefab";
                    if (project.Exists(guess)) avatarRel = guess;
                }
                if (avatarRel.Length == 0) {
                    var discovered = DiscoverAvatarPrefab(project);
                    avatarRel = discovered.Item1 ?? "";
                    candidates = discovered.Item2;
                }
                if (avatarRel.Length == 0)
                    throw new PrecheckError("No avatar prefab containing FaceEmoLauncherComponent found under Assets/. Pass --avatar-prefab.");
                if (candidates.Count > 1) {
                    report.Warn("avatar-prefab.discovery",
                        candidates.Count + " prefabs contain FaceEmoLauncherComponent; checking newest " + avatarRel + ". " +
                        "Pass --avatar-prefab to choose explicitly. candidates=" + PyListRepr(candidates.Take(8)));
                }
            }
            report.Info("avatar-prefab", "checking avatar prefab: " + avatarRel, avatarRel);

            var avatarGraph = PrefabGraph(project, avatarRel);
            var fieldOverrides = BuildPrefabFieldOverrides(project, avatarGraph);
            var sourceFxGestures = ParseSourceFaceMotionGestureTransitions(
                project, avatarRel, avatarGraph, fieldOverrides);
            var launchers = ComponentDocs(project, avatarGraph, "FaceEmoLauncherComponent.cs");
            if (launchers.Count == 0) {
                report.Fail("faceemo.launcher", "FaceEmoLauncherComponent not found in avatar prefab graph", avatarRel, "m_Script");
            } else if (launchers.Count > 1) {
                var locs = new List<string>();
                foreach (var pair in launchers) {
                    var goId = FieldScalar(pair.Value.Lines, "m_GameObject", 2) ?? "";
                    locs.Add(pair.Key + "#" + pair.Value.FileId + "(go " + goId + ")");
                }
                report.Fail("faceemo.launcher.duplicate", launchers.Count + " FaceEmoLauncherComponent found; expected exactly 1: " + PyListRepr(locs), avatarRel, "FaceEmoLauncherComponent");
            } else {
                var lpath = launchers[0].Key;
                var ldoc = launchers[0].Value;
                var enabled = FieldScalar(ldoc.Lines, "m_Enabled", 2);
                report.Passed("faceemo.launcher", "1 launcher (" + lpath + "#" + ldoc.FileId + ", enabled=" + (enabled ?? "") + ")", lpath, "FaceEmoLauncherComponent");
            }

            string projectAssetRel = null;
            KeyValuePair<string, Doc>? launcherDoc = launchers.Count > 0 ? (KeyValuePair<string, Doc>?)launchers[0] : null;
            if (launcherDoc.HasValue) {
                var lpath = launcherDoc.Value.Key;
                var ldoc = launcherDoc.Value.Value;
                foreach (var field in new[] { "AV3Setting", "ThumbnailSetting" }) {
                    var reference = ComponentFieldRef(fieldOverrides, lpath, ldoc, field);
                    if (reference != null && !string.IsNullOrEmpty(reference.Guid)) {
                        var candidate = project.ResolveGuid(reference.Guid);
                        if (!string.IsNullOrEmpty(candidate) && candidate.ToLowerInvariant().EndsWith(".asset", StringComparison.Ordinal)) {
                            projectAssetRel = candidate;
                            break;
                        }
                    }
                }
            }
            if (projectAssetRel == null) {
                foreach (var pair in ComponentDocs(project, avatarGraph, "MenuRepositoryComponent.cs")) {
                    var reference = ComponentFieldRef(fieldOverrides, pair.Key, pair.Value, "SerializableMenu");
                    if (reference != null && !string.IsNullOrEmpty(reference.Guid)) {
                        var candidate = project.ResolveGuid(reference.Guid);
                        if (!string.IsNullOrEmpty(candidate)) { projectAssetRel = candidate; break; }
                    }
                }
            }
            if (projectAssetRel == null) {
                foreach (var pair in ComponentDocs(project, avatarGraph, "RestorationCheckpoint.cs")) {
                    var reference = ComponentFieldRef(fieldOverrides, pair.Key, pair.Value, "LatestBackup");
                    if (reference != null && !string.IsNullOrEmpty(reference.Guid)) {
                        var candidate = project.ResolveGuid(reference.Guid);
                        if (!string.IsNullOrEmpty(candidate)) { projectAssetRel = candidate; break; }
                    }
                }
            }
            if (projectAssetRel == null || !project.Exists(projectAssetRel)) {
                report.Fail("faceemo.project", "FaceEmoProject asset referenced by prefab could not be resolved", avatarRel, "FaceEmoLauncherComponent.AV3Setting");
                return report;
            }
            report.Info("faceemo.project", "FaceEmoProject asset: " + projectAssetRel, projectAssetRel);

            var assetDocs = project.Docs(projectAssetRel);
            var assetById = project.DocsById(projectAssetRel);
            Doc projectMain = null;
            foreach (var d in assetDocs) {
                if (GetBlock(d.Lines, "SerializableMenu", 2).Item1 != null && GetBlock(d.Lines, "AV3Setting", 2).Item1 != null) {
                    projectMain = d;
                    break;
                }
            }
            if (projectMain == null) {
                var mainId = project.MetaMainFileId(projectAssetRel);
                if (!string.IsNullOrEmpty(mainId) && assetById.TryGetValue(mainId, out var mainDoc)) projectMain = mainDoc;
            }
            if (projectMain == null) {
                report.Fail("faceemo.project.main", "FaceEmoProject main object not found in asset", projectAssetRel, "FaceEmoProject");
                return report;
            }

            var smRef = ParseRef(FieldScalar(projectMain.Lines, "SerializableMenu", 2));
            var avRef = ParseRef(FieldScalar(projectMain.Lines, "AV3Setting", 2));
            Doc smDoc = null, avDoc = null;
            if (smRef != null) assetById.TryGetValue(smRef.FileId, out smDoc);
            if (avRef != null) assetById.TryGetValue(avRef.FileId, out avDoc);

            MenuContainer registeredInfo = null;
            MenuContainer unregisteredInfo = null;
            if (smDoc == null) {
                report.Fail("faceemo.menu", "SerializableMenu subasset missing/not linked from FaceEmoProject", projectAssetRel, "SerializableMenu");
            } else {
                var regRef = ParseRef(FieldScalar(smDoc.Lines, "Registered", 2));
                var unregRef = ParseRef(FieldScalar(smDoc.Lines, "Unregistered", 2));
                Doc regDoc = null, unregDoc = null;
                if (regRef != null) assetById.TryGetValue(regRef.FileId, out regDoc);
                if (unregRef != null) assetById.TryGetValue(unregRef.FileId, out unregDoc);
                registeredInfo = regDoc != null ? ParseMenuContainer(project, projectAssetRel, regDoc, new List<string>()) : null;
                unregisteredInfo = unregDoc != null ? ParseMenuContainer(project, projectAssetRel, unregDoc, new List<string>()) : null;

                report.Info("menu.registered.contents", SummarizeList(registeredInfo), projectAssetRel, "SerializableMenu.Registered/Types,Ids,Modes,Groups");
                report.Info("menu.unregistered.contents", SummarizeList(unregisteredInfo), projectAssetRel, "SerializableMenu.Unregistered/Types,Ids,Modes,Groups");
                ValidateMenuContainer(report, "Registered", registeredInfo, projectAssetRel);
                ValidateMenuContainer(report, "Unregistered", unregisteredInfo, projectAssetRel);

                var regNonempty = ListHasEntries(registeredInfo);
                if (regNonempty) report.Passed("menu.registered.nonempty", SummarizeList(registeredInfo), projectAssetRel, "SerializableMenu.Registered");
                else if (options.RequireRegistered || options.ExpectExpressions.Count > 0)
                    report.Fail("menu.registered.nonempty", "Registered is empty; added expressions cannot appear in generated ExpressionsMenu", projectAssetRel, "SerializableMenu.Registered");
                else if (options.DistinguishDefaultShell && ListHasEntries(unregisteredInfo))
                    report.Fail("menu.registered.nonempty", "Registered is empty while Unregistered contains user expressions; register the user expressions in SerializableMenu.Registered (not the Face Emo default shell)", projectAssetRel, "SerializableMenu.Registered");
                else
                    report.Warn("menu.registered.nonempty", "Registered is empty (default FaceEmo shell only). Pass --require-registered or --expect-expression to make this blocking.", projectAssetRel, "SerializableMenu.Registered");

                var regModes = FlattenModes(registeredInfo).Where(m => string.IsNullOrEmpty(m.Missing)).ToList();
                var unregModes = FlattenModes(unregisteredInfo).Where(m => string.IsNullOrEmpty(m.Missing)).ToList();
                if (sourceFxGestures.TransitionCount > 0 && regModes.Count > 0) {
                    var animatedModes = regModes.Where(m => m.HasAnimation).ToList();
                    if (animatedModes.Count > 0) {
                        report.Passed("menu.expression.source_fx_imported",
                            "source FX has " + sourceFxGestures.TransitionCount +
                            " face-motion gesture transition(s); Registered contains " + animatedModes.Count +
                            " animated expression mode(s)",
                            projectAssetRel, "SerializableMode.ChangeDefaultFace");
                    } else if (regModes.Any(m => m.ChangeDefaultFace)) {
                        report.Fail("menu.expression.source_fx_imported",
                            "source FX has " + sourceFxGestures.TransitionCount +
                            " face-motion gesture transition(s), but Registered contains only default-face Neutral mode(s) " +
                            "with no imported animation; Face Emo 1.7.0 importer must preserve source gesture expressions",
                            projectAssetRel, "SerializableMode.ChangeDefaultFace");
                    }
                }
                if (options.DistinguishDefaultShell && regNonempty) {
                    foreach (var m in regModes.Where(m => !m.HasAnimation)) {
                        if (m.ChangeDefaultFace)
                            report.Info("menu.expression.registered", "'" + ModeDisplay(m) + "' is the Registered default-face mode (ChangeDefaultFace=1, no animation clip) and is allowed alongside animated Registered user expressions", projectAssetRel, "SerializableMode.ChangeDefaultFace");
                        else
                            report.Fail("menu.expression.registered", "'" + ModeDisplay(m) + "' is Registered but has no animation clip GUID (empty user expression)", projectAssetRel, "SerializableMode.Animation/Branches");
                    }
                }
                foreach (var expected in options.ExpectExpressions) {
                    var matchesReg = regModes.Where(m => NormalizeName(m.Display) == NormalizeName(expected)).ToList();
                    var matchesUnreg = unregModes.Where(m => NormalizeName(m.Display) == NormalizeName(expected)).ToList();
                    if (matchesReg.Count > 0) {
                        var m = matchesReg[0];
                        var anims = m.BranchAnimationGuids.Count > 0 ? m.BranchAnimationGuids : new List<string> { m.AnimationGuid };
                        if (m.HasAnimation)
                            report.Passed("menu.expression.registered", "'" + expected + "' is Registered (mode " + m.FileId + ", path=" + PyListRepr(m.Path) + ", animation GUIDs=" + PyListRepr(anims) + ")", projectAssetRel, "SerializableMode.DisplayName");
                        else if (m.ChangeDefaultFace)
                            report.Passed("menu.expression.registered", "'" + expected + "' is the Registered default-face mode (mode " + m.FileId + ", ChangeDefaultFace=1, no animation clip)", projectAssetRel, "SerializableMode.ChangeDefaultFace");
                        else
                            report.Fail("menu.expression.registered", "'" + expected + "' is Registered but has no animation clip GUID (empty expression)", projectAssetRel, "SerializableMode.Animation/Branches");
                    } else if (matchesUnreg.Count > 0) {
                        report.Fail("menu.expression.registered", "'" + expected + "' exists only in Unregistered (not exported to generated menu/published FX); register it in SerializableMenu.Registered", projectAssetRel, "SerializableMenu.Registered/Unregistered");
                    } else {
                        report.Fail("menu.expression.registered", "'" + expected + "' not found in Registered modes. Registered displays=" + PyListRepr(regModes.Select(m => m.Display)), projectAssetRel, "SerializableMenu.Registered");
                    }
                }
            }

            string generatedPrefabRel = null;
            if (avDoc == null) {
                report.Fail("faceemo.av3setting", "AV3Setting subasset missing/not linked", projectAssetRel, "AV3Setting");
            } else {
                var targetRef = ParseRef(FieldScalar(avDoc.Lines, "TargetAvatar", 2));
                var targetPath = FieldScalar(avDoc.Lines, "TargetAvatarPath", 2) ?? "";
                var marRef = ParseRef(FieldScalar(avDoc.Lines, "MARootObjectPrefab", 2));
                if (marRef != null && !string.IsNullOrEmpty(marRef.Guid)) {
                    generatedPrefabRel = project.ResolveGuid(marRef.Guid);
                    if (string.IsNullOrEmpty(generatedPrefabRel) || !project.Exists(generatedPrefabRel)) {
                        report.Fail("faceemo.marootprefab", "AV3Setting.MARootObjectPrefab guid " + marRef.Guid + " does not resolve", projectAssetRel, "AV3Setting.MARootObjectPrefab");
                        generatedPrefabRel = null;
                    } else {
                        report.Passed("faceemo.marootprefab", "MARootObjectPrefab resolves to " + generatedPrefabRel + " (root fileID " + marRef.FileId + ")", projectAssetRel, "AV3Setting.MARootObjectPrefab");
                    }
                } else {
                    report.Fail("faceemo.marootprefab", "AV3Setting.MARootObjectPrefab reference missing", projectAssetRel, "AV3Setting.MARootObjectPrefab");
                }
                var targetPresent = targetRef != null && targetRef.FileId != "" && targetRef.FileId != "0";
                if (targetPresent) report.Passed("faceemo.av3setting.targetavatar", "AV3Setting.TargetAvatar fileID=" + targetRef.FileId + " TargetAvatarPath='" + targetPath + "'", projectAssetRel, "AV3Setting.TargetAvatar");
                else if (targetPath.Length > 0) report.Info("faceemo.av3setting.targetavatar", "AV3Setting.TargetAvatar=0 in persistent project asset (scene-bound), TargetAvatarPath='" + targetPath + "'", projectAssetRel, "AV3Setting.TargetAvatar");
                else report.Fail("faceemo.av3setting.targetavatar", "AV3Setting has neither TargetAvatar nor TargetAvatarPath", projectAssetRel, "AV3Setting.TargetAvatar/TargetAvatarPath");

                if (options.ValidateTargetAvatarPath) {
                    var rootName = ResolvePrefabRootName(project, avatarRel);
                    if (rootName.Length == 0) {
                        report.Fail("faceemo.av3setting.targetavatar_path", "Could not resolve saved variant root name from " + avatarRel + " to validate AV3Setting.TargetAvatarPath='" + targetPath + "'", projectAssetRel, "AV3Setting.TargetAvatarPath");
                    } else {
                        var expectedPath = "/" + rootName;
                        if (string.Equals(targetPath, expectedPath, StringComparison.Ordinal))
                            report.Passed("faceemo.av3setting.targetavatar_path", "AV3Setting.TargetAvatarPath='" + targetPath + "' matches saved variant root name '" + rootName + "'", projectAssetRel, "AV3Setting.TargetAvatarPath");
                        else
                            report.Fail("faceemo.av3setting.targetavatar_path", "AV3Setting.TargetAvatarPath='" + targetPath + "' does not match saved variant root name '" + rootName + "' (expected '" + expectedPath + "'; saved prefab " + avatarRel + ")", projectAssetRel, "AV3Setting.TargetAvatarPath");
                    }
                }

                var defaults = "{" + string.Join(", ", new[] {
                    "ReplaceBlink", "ExpressionDefaults_BlinkEnabled", "ExpressionDefaults_MouthTrackingEnabled",
                    "ExpressionDefaults_EyeTrackingEnabled", "ExpressionDefaults_MouthMorphCancelerEnabled",
                }.Select(k => PyRepr(k) + ": " + PyRepr(FieldScalar(avDoc.Lines, k, 2) ?? ""))) + "}";
                report.Info("faceemo.av3setting.defaults", "settings only, NOT runtime proof: " + defaults, projectAssetRel, "AV3Setting defaults");
            }

            var checkpoints = ComponentDocs(project, avatarGraph, "RestorationCheckpoint.cs");
            var checkpointOk = false;
            foreach (var pair in checkpoints) {
                var path = pair.Key;
                var d = pair.Value;
                var reference = ComponentFieldRef(fieldOverrides, path, d, "TargetAvatar");
                if (reference == null) continue;
                if (!string.IsNullOrEmpty(reference.Guid)) {
                    var resolved = project.ResolveGuid(reference.Guid);
                    if (!string.IsNullOrEmpty(resolved) && project.Exists(resolved)) {
                        checkpointOk = true;
                        report.Passed("prefab.targetavatar", "RestorationCheckpoint.TargetAvatar references external asset " + resolved + " (fileID " + reference.FileId + ")", path, "RestorationCheckpoint.TargetAvatar");
                    }
                } else if (reference.FileId != "" && reference.FileId != "0") {
                    var res = ResolvePrefabFileId(project, avatarRel, path, reference.FileId, avatarGraph);
                    if (res.Doc != null) {
                        var targetDoc = res.Doc;
                        var tscript = project.ScriptName(targetDoc);
                        var tguid = (ParseRef(FieldScalar(targetDoc.Lines, "m_Script", 2)) ?? new Ref()).Guid;
                        var desc = tscript.ToLowerInvariant() == "vrcsdk3a.dll" || tscript.ToLowerInvariant() == "vrcavatardescriptor.cs" || tguid == VrcAvatarDescriptorGuid || targetDoc.Stripped;
                        checkpointOk = true;
                        report.Passed("prefab.targetavatar",
                            "RestorationCheckpoint.TargetAvatar resolves fileID " + reference.FileId + " " + res.Where +
                            " (component=" + path + "; type=" + targetDoc.TypeName + ", script_guid=" + (tguid.Length > 0 ? tguid : "none") +
                            ", stripped=" + (targetDoc.Stripped ? "True" : "False") + ", descriptor=" + (desc ? "True" : "False") + ")",
                            res.Prefab, "RestorationCheckpoint.TargetAvatar(fileID " + reference.FileId + ")");
                    } else {
                        var extra = res.Notes.Count > 0 ? "; notes=" + PyListRepr(res.Notes) : "";
                        report.Fail("prefab.targetavatar",
                            "RestorationCheckpoint.TargetAvatar fileID " + reference.FileId + " does not resolve in checked prefab " + avatarRel +
                            " or its prefab parent/nested sources (component=" + path + "; searched=" + PyListRepr(res.Searched) + extra + ")",
                            avatarRel, "RestorationCheckpoint.TargetAvatar(fileID " + reference.FileId + ")");
                    }
                }
            }
            if (checkpoints.Count == 0) {
                report.Warn("prefab.targetavatar", "RestorationCheckpoint component not found in avatar prefab graph; relying on AV3Setting.TargetAvatarPath", avatarRel, "RestorationCheckpoint");
            } else if (!checkpointOk) {
                var avPath = avDoc != null ? (FieldScalar(avDoc.Lines, "TargetAvatarPath", 2) ?? "") : "";
                if (avPath.Length > 0)
                    report.Info("prefab.targetavatar", "RestorationCheckpoint.TargetAvatar is not a resolvable local/external reference; relying on AV3Setting.TargetAvatarPath='" + avPath + "'", avatarRel, "RestorationCheckpoint.TargetAvatar");
                else
                    report.Fail("prefab.targetavatar", "No valid TargetAvatar reference in variant or AV3Setting path", avatarRel, "RestorationCheckpoint.TargetAvatar");
            }

            var repos = ComponentDocs(project, avatarGraph, "MenuRepositoryComponent.cs");
            if (repos.Count > 0) {
                foreach (var pair in repos) {
                    var path = pair.Key;
                    var d = pair.Value;
                    var reference = ComponentFieldRef(fieldOverrides, path, d, "SerializableMenu");
                    if (reference != null && !string.IsNullOrEmpty(reference.Guid)) {
                        var resolved = project.ResolveGuid(reference.Guid);
                        if (resolved == projectAssetRel) report.Passed("prefab.menu_repository", "MenuRepositoryComponent.SerializableMenu references " + resolved + " (fileID " + reference.FileId + ")", path, "MenuRepositoryComponent.SerializableMenu");
                        else if (!string.IsNullOrEmpty(resolved)) report.Warn("prefab.menu_repository", "MenuRepositoryComponent.SerializableMenu references " + resolved + ", expected " + projectAssetRel, path, "MenuRepositoryComponent.SerializableMenu");
                        else report.Fail("prefab.menu_repository", "MenuRepositoryComponent.SerializableMenu guid " + reference.Guid + " unresolvable", path, "MenuRepositoryComponent.SerializableMenu");
                    } else {
                        report.Fail("prefab.menu_repository", "MenuRepositoryComponent.SerializableMenu missing", path, "MenuRepositoryComponent.SerializableMenu");
                    }
                }
            } else {
                report.Warn("prefab.menu_repository", "MenuRepositoryComponent not found in avatar prefab graph", avatarRel, "MenuRepositoryComponent");
            }

            string exmenuRel = null;
            string fxRel = null;
            var maParamNames = new HashSet<string>();

            if (!string.IsNullOrEmpty(generatedPrefabRel)) {
                var feGraph = PrefabGraph(project, generatedPrefabRel);
                var nestedGuids = project.PrefabInstances(avatarRel).Select(r => r.Guid).ToList();
                var nestedPaths = nestedGuids.Select(g => project.ResolveGuid(g)).ToList();
                string feGuid = null;
                var meta = project.FullPath(generatedPrefabRel + ".meta");
                if (File.Exists(meta)) {
                    foreach (var line in File.ReadAllLines(meta, Encoding.UTF8)) {
                        var m = Regex.Match(line.Trim(), @"^guid:\s*([0-9a-fA-F]{32})");
                        if (m.Success) { feGuid = m.Groups[1].Value.ToLowerInvariant(); break; }
                    }
                }
                var included = nestedPaths.Contains(generatedPrefabRel) || (!string.IsNullOrEmpty(feGuid) && nestedGuids.Any(g => g.ToLowerInvariant() == feGuid));
                if (!included) {
                    var found = false;
                    foreach (var path in avatarGraph.Select(p => p.Key).Distinct()) {
                        foreach (var r in project.PrefabInstances(path)) {
                            var rp = project.ResolveGuid(r.Guid);
                            if (rp == generatedPrefabRel || (!string.IsNullOrEmpty(feGuid) && r.Guid.ToLowerInvariant() == feGuid)) { found = true; break; }
                        }
                        if (found) break;
                    }
                    included = found;
                }
                if (included) report.Passed("prefab.faceemoprefab", "avatar prefab includes generated FaceEmoPrefab " + generatedPrefabRel, avatarRel, "PrefabInstance.m_SourcePrefab");
                else report.Fail("prefab.faceemoprefab", "avatar prefab does not include generated FaceEmoPrefab " + generatedPrefabRel, avatarRel, "PrefabInstance.m_SourcePrefab");

                var mergeDocs = ComponentDocs(project, feGraph, "modularavatarmergeanimator.cs");
                var menuDocs = ComponentDocs(project, feGraph, "modularavatarmenuinstaller.cs");
                var paramDocs = ComponentDocs(project, feGraph, "modularavatarparameters.cs");

                if (mergeDocs.Count > 0) {
                    KeyValuePair<string, Doc>? picked = null;
                    string resolved = null, layerType = null;
                    foreach (var pair in mergeDocs) {
                        var aref = ParseRef(FieldScalar(pair.Value.Lines, "animator", 2));
                        var r = aref != null && !string.IsNullOrEmpty(aref.Guid) ? project.ResolveGuid(aref.Guid) : null;
                        var lt = FieldScalar(pair.Value.Lines, "layerType", 2);
                        if (!string.IsNullOrEmpty(r) && project.Exists(r)) { picked = pair; resolved = r; layerType = lt; break; }
                    }
                    if (picked.HasValue) {
                        fxRel = resolved;
                        if (!string.IsNullOrEmpty(layerType) && layerType != "5")
                            report.Fail("faceemoprefab.merge_animator", "ModularAvatarMergeAnimator.layerType=" + layerType + ", expected 5 (FX)", picked.Value.Key, "ModularAvatarMergeAnimator.layerType");
                        else
                            report.Passed("faceemoprefab.merge_animator", "ModularAvatarMergeAnimator present (layerType=" + (layerType ?? "") + ", animator=" + resolved + ")", picked.Value.Key, "ModularAvatarMergeAnimator.animator");
                    } else {
                        report.Fail("faceemoprefab.merge_animator", "ModularAvatarMergeAnimator exists but animator reference does not resolve to an existing controller", generatedPrefabRel, "ModularAvatarMergeAnimator.animator");
                    }
                } else {
                    report.Fail("faceemoprefab.merge_animator", "ModularAvatarMergeAnimator missing from FaceEmoPrefab", generatedPrefabRel, "ModularAvatarMergeAnimator");
                }

                if (menuDocs.Count > 0) {
                    KeyValuePair<string, Doc>? pickedMenu = null;
                    string resolved = null;
                    foreach (var pair in menuDocs) {
                        var mref = ParseRef(FieldScalar(pair.Value.Lines, "menuToAppend", 2));
                        var r = mref != null && !string.IsNullOrEmpty(mref.Guid) ? project.ResolveGuid(mref.Guid) : null;
                        if (!string.IsNullOrEmpty(r) && project.Exists(r)) { pickedMenu = pair; resolved = r; break; }
                    }
                    if (pickedMenu.HasValue) {
                        exmenuRel = resolved;
                        report.Passed("faceemoprefab.menu_installer", "ModularAvatarMenuInstaller present (menuToAppend=" + resolved + ")", pickedMenu.Value.Key, "ModularAvatarMenuInstaller.menuToAppend");
                    } else {
                        report.Fail("faceemoprefab.menu_installer", "ModularAvatarMenuInstaller exists but menuToAppend does not resolve to an existing ExpressionsMenu asset", generatedPrefabRel, "ModularAvatarMenuInstaller.menuToAppend");
                    }
                } else {
                    report.Fail("faceemoprefab.menu_installer", "ModularAvatarMenuInstaller missing from FaceEmoPrefab", generatedPrefabRel, "ModularAvatarMenuInstaller");
                }

                if (paramDocs.Count > 0) {
                    var info = CollectMaParameters(project, feGraph);
                    maParamNames = info.Names;
                    if (info.Entries.Count > 0)
                        report.Passed("faceemoprefab.parameters", "ModularAvatarParameters present with " + info.Entries.Count + " entries (" + maParamNames.Count + " names/prefixes/remaps)", info.Sources[0].Key, "ModularAvatarParameters.parameters");
                    else
                        report.Fail("faceemoprefab.parameters", "ModularAvatarParameters exists but parameters list is empty", generatedPrefabRel, "ModularAvatarParameters.parameters");
                } else {
                    report.Fail("faceemoprefab.parameters", "ModularAvatarParameters missing from FaceEmoPrefab", generatedPrefabRel, "ModularAvatarParameters");
                }
            } else {
                report.Fail("faceemoprefab", "Generated FaceEmoPrefab reference unavailable; cannot verify MA components/menu/FX", projectAssetRel, "AV3Setting.MARootObjectPrefab");
            }

            ExmenuInfo menuInfo = null;
            FxInfo fxInfo = null;
            if (!string.IsNullOrEmpty(exmenuRel)) {
                if (!exmenuRel.ToLowerInvariant().EndsWith(".asset", StringComparison.Ordinal)) {
                    report.Fail("exmenu.path", "menuToAppend is not an .asset: " + exmenuRel, exmenuRel, "menuToAppend");
                } else {
                    menuInfo = ParseExmenu(project, exmenuRel);
                    if (!menuInfo.RootFound) {
                        report.Fail("exmenu.root", "ExpressionsMenu root document not found", exmenuRel, "controls");
                    } else {
                        var controls = menuInfo.Controls;
                        if (controls.Count > 0) {
                            var menuCount = controls.Select(c => string.Join("/", c.Key)).Distinct().Count();
                            var names = controls.Select(c => c.Value.Name).Take(12).ToList();
                            report.Passed("exmenu.controls", controls.Count + " menu controls across " + menuCount + " menus; root='" + menuInfo.RootName + "' names=" + PyListRepr(names), exmenuRel, "controls");
                        } else {
                            report.Fail("exmenu.controls", "ExpressionsMenu has no controls", exmenuRel, "controls");
                        }
                        if (menuInfo.Dangling.Count > 0)
                            report.Fail("exmenu.submenu", "dangling subMenu references: " + PyListRepr(menuInfo.Dangling), exmenuRel, "controls[].subMenu");
                        if (menuInfo.UnreachableDocs.Count > 0)
                            report.Warn("exmenu.submenu", "unreachable menu documents (not linked from root): " + PyListRepr(menuInfo.UnreachableDocs.OrderBy(x => x, StringComparer.Ordinal)), exmenuRel, "subMenu");
                        var byIdMenu = project.DocsById(exmenuRel);
                        foreach (var pair in menuInfo.ControlsByDoc) {
                            if (pair.Value.Count > 8) {
                                var dname = byIdMenu.TryGetValue(pair.Key, out var mdoc) ? (FieldScalar(mdoc.Lines, "m_Name", 2) ?? "") : "";
                                if (dname.Length == 0) dname = pair.Key;
                                report.Fail("exmenu.controls.limit", "ExpressionsMenu '" + dname + "' has " + pair.Value.Count + " controls (>8 VRChat limit)", exmenuRel, "controls[" + pair.Key + "]");
                            }
                        }
                        var regDisplay = new HashSet<string>();
                        if (registeredInfo != null) {
                            foreach (var m in FlattenModes(registeredInfo)) {
                                if (!string.IsNullOrEmpty(m.Display)) regDisplay.Add(NormalizeName(m.Display));
                            }
                        }
                        var menuNamesNorm = new HashSet<string>(menuInfo.Names.Where(n => !string.IsNullOrEmpty(n)).Select(NormalizeName));
                        var missingModes = regDisplay.Where(d => d.Length > 0 && !menuNamesNorm.Contains(d)).OrderBy(x => x, StringComparer.Ordinal).ToList();
                        if (regDisplay.Count > 0) {
                            if (missingModes.Count > 0)
                                report.Fail("exmenu.registered_export", "Registered mode display names missing from generated ExpressionsMenu controls: " + PyListRepr(missingModes), exmenuRel, "controls[].name");
                            else
                                report.Passed("exmenu.registered_export", "all " + regDisplay.Count + " Registered mode display names appear in ExpressionsMenu controls", exmenuRel, "controls[].name");
                        }
                        foreach (var expected in options.ExpectExpressions) {
                            if (menuNamesNorm.Contains(NormalizeName(expected)))
                                report.Passed("exmenu.expression", "expected expression '" + expected + "' appears in generated ExpressionsMenu controls", exmenuRel, "controls[].name");
                            else
                                report.Fail("exmenu.expression", "expected expression '" + expected + "' is missing from generated ExpressionsMenu controls; controls=" + PyListRepr(menuInfo.Names.OrderBy(x => x, StringComparer.Ordinal)), exmenuRel, "controls[].name");
                        }
                    }
                }
            } else if (!string.IsNullOrEmpty(generatedPrefabRel)) {
                report.Fail("exmenu.path", "Generated ExMenu path not resolved from ModularAvatarMenuInstaller.menuToAppend", generatedPrefabRel, "ModularAvatarMenuInstaller.menuToAppend");
            }

            if (!string.IsNullOrEmpty(fxRel)) {
                if (!fxRel.ToLowerInvariant().EndsWith(".controller", StringComparison.Ordinal)) {
                    report.Fail("fx.path", "MergeAnimator.animator is not an AnimatorController: " + fxRel, fxRel, "animator");
                } else {
                    fxInfo = ParseFx(project, fxRel);
                    if (!fxInfo.ControllerFound) {
                        report.Fail("fx.controller", "AnimatorController document/parameters not found", fxRel, "m_AnimatorParameters");
                    } else {
                        if (fxInfo.Parameters.Count > 0)
                            report.Passed("fx.parameters", fxInfo.Parameters.Count + " parameters defined (e.g. " + PyListRepr(fxInfo.Parameters.OrderBy(x => x, StringComparer.Ordinal).Take(12)) + ")", fxRel, "m_AnimatorParameters");
                        else
                            report.Fail("fx.parameters", "AnimatorController defines no parameters", fxRel, "m_AnimatorParameters");
                        if (fxInfo.States == 0) {
                            report.Fail("fx.states", "AnimatorController has no AnimatorState documents", fxRel, "AnimatorState");
                        } else if (fxInfo.WdOn > 0 && fxInfo.WdOff > 0) {
                            report.Fail("fx.write_defaults", "mixed Write Defaults: ON=" + fxInfo.WdOn + ", OFF=" + fxInfo.WdOff + " across " + fxInfo.States + " states", fxRel, "AnimatorState.m_WriteDefaultValues");
                        } else {
                            var wdState = fxInfo.WdOn > 0 ? "ON" : "OFF";
                            report.Passed("fx.write_defaults", "uniform Write Defaults=" + wdState + " across " + fxInfo.States + " states (ON=" + fxInfo.WdOn + ", OFF=" + fxInfo.WdOff + ")", fxRel, "AnimatorState.m_WriteDefaultValues");
                        }
                        if (fxInfo.Layers == 0) report.Fail("fx.layers", "AnimatorController has no layers", fxRel, "m_AnimatorLayers");
                        var undefinedEvents = fxInfo.ConditionEvents.Where(e => !fxInfo.Parameters.Contains(e)).OrderBy(x => x, StringComparer.Ordinal).ToList();
                        // Item 241 (BUG10): Face Emo 1.7.0 TemplateFxGenerator.RemoveParameters()
                        // strips CN_EMOTE_SELECT_PRIORITY_RIGHT,
                        // CN_EMOTE_SELECT_ONLY_LEFT, and CN_EMOTE_SELECT_ONLY_RIGHT while
                        // FxTemplate_Basic.controller keeps orphan condition docs naming them.
                        // KaihenFactory auto-init restores those Bool definitions on generated
                        // FX; arbitrary undefined transition conditions stay non-blocking WARN.
                        if (undefinedEvents.Count > 0) report.Warn("fx.condition_params", "transition condition events not in AnimatorParameters: " + PyListRepr(undefinedEvents), fxRel, "m_ConditionEvent");
                        var undefinedStateParams = fxInfo.StateParamRefs.Where(e => !fxInfo.Parameters.Contains(e)).OrderBy(x => x, StringComparer.Ordinal).ToList();
                        if (undefinedStateParams.Count > 0) report.Warn("fx.state_params", "state parameter references not in AnimatorParameters: " + PyListRepr(undefinedStateParams), fxRel, "AnimatorState parameters");
                    }
                }
            } else if (!string.IsNullOrEmpty(generatedPrefabRel)) {
                report.Fail("fx.path", "Generated FX controller path not resolved from ModularAvatarMergeAnimator.animator", generatedPrefabRel, "ModularAvatarMergeAnimator.animator");
            }

            if (menuInfo != null && menuInfo.RootFound) {
                var defined = new HashSet<string>(fxInfo != null ? fxInfo.Parameters : new HashSet<string>());
                foreach (var n in maParamNames) defined.Add(n);
                var menuParams = menuInfo.ParameterNames.OrderBy(x => x, StringComparer.Ordinal).ToList();
                if (menuParams.Count > 0) {
                    var undefined = menuParams.Where(p => !defined.Contains(p)).ToList();
                    if (undefined.Count > 0)
                        report.Fail("menu.parameters.defined", "ExpressionsMenu control parameters not defined in FX controller/MA Parameters: " + PyListRepr(undefined) + " (defined FX=" + (fxInfo != null ? fxInfo.Parameters.Count : 0) + ", MA=" + maParamNames.Count + ")", exmenuRel, "controls[].parameter.name");
                    else
                        report.Passed("menu.parameters.defined", "all " + menuParams.Count + " menu control parameter names are defined in FX controller/MA Parameters: " + PyListRepr(menuParams), exmenuRel, "controls[].parameter.name");
                } else {
                    report.Warn("menu.parameters.defined", "ExpressionsMenu has no parameter-backed controls (only submenus?)", exmenuRel, "controls[].parameter.name");
                }
            }

            if (!string.IsNullOrEmpty(exmenuRel) && !string.IsNullOrEmpty(fxRel)) {
                var exParent = ParentDir(exmenuRel);
                var fxParent = ParentDir(fxRel);
                if (exParent != fxParent)
                    report.Warn("generated.same_dir", "ExMenu and FX controller are in different folders: " + exParent + " vs " + fxParent, exmenuRel, "menuToAppend/animator");
                else
                    report.Passed("generated.same_dir", "ExMenu and FX controller generated together in " + exParent, exmenuRel, "generated pair");
                foreach (var pair in new[] { new KeyValuePair<string, string>("ExMenu", exmenuRel), new KeyValuePair<string, string>("FX", fxRel) }) {
                    if (!pair.Value.StartsWith("Assets/Suzuryg/FaceEmo/Generated/", StringComparison.Ordinal))
                        report.Warn("generated.location", pair.Key + " asset is outside Assets/Suzuryg/FaceEmo/Generated/: " + pair.Value, pair.Value);
                }
            }

            var syncDocs = new List<KeyValuePair<string, Doc>>();
            var shapeDocs = new List<KeyValuePair<string, Doc>>();
            foreach (var pair in avatarGraph) {
                var d = pair.Value;
                if (d.Stripped || (d.TypeName != "MonoBehaviour" && d.ClassId != 114)) continue;
                var sn = project.ScriptName(d).ToLowerInvariant();
                if (sn == "modularavatarblendshapesync.cs") syncDocs.Add(pair);
                else if (sn == "modularavatarshapechanger.cs") shapeDocs.Add(pair);
            }
            var syncBindings = 0;
            var syncBad = new List<string>();
            foreach (var pair in syncDocs) {
                var raw = ParseListField(pair.Value.Lines, "Bindings", 2);
                if (raw.Count == 0) {
                    syncBad.Add(pair.Key + "#" + pair.Value.FileId + ": Bindings empty");
                    continue;
                }
                for (var i = 0; i < raw.Count; i++) {
                    if (!(raw[i] is List<string>)) continue;
                    syncBindings++;
                    var bs = ItemField(raw[i], "Blendshape", 4) ?? "";
                    var legacy = ItemField(raw[i], "ReferenceBlendshape", 4) ?? "";
                    if (bs.Length == 0)
                        syncBad.Add(pair.Key + "#" + pair.Value.FileId + "[" + i + "]: field 'Blendshape' empty" + (legacy.Length > 0 ? " (legacy 'ReferenceBlendshape'=" + PyRepr(legacy) + ")" : ""));
                }
            }
            var shapeNames = new List<string>();
            foreach (var pair in shapeDocs) {
                var raw = ParseListField(pair.Value.Lines, "m_shapes", 2);
                if (raw.Count == 0) raw = ParseListField(pair.Value.Lines, "Shapes", 2);
                foreach (var item in raw) {
                    if (!(item is List<string>)) continue;
                    var nm = ItemField(item, "ShapeName", 4) ?? "";
                    if (nm.Length > 0) shapeNames.Add(nm);
                }
            }
            if (syncBad.Count > 0)
                report.Fail("blendshape.serialized_bindings", "Malformed MA BlendshapeSync serialized bindings: " + string.Join("; ", syncBad.Take(6)), avatarRel, "ModularAvatarBlendshapeSync.Bindings");
            else if (syncDocs.Count > 0)
                report.Passed("blendshape.serialized_bindings", syncDocs.Count + " ModularAvatarBlendshapeSync component(s), " + syncBindings + " binding(s) have serialized 'Blendshape' names", avatarRel, "ModularAvatarBlendshapeSync.Bindings");
            else
                report.Info("blendshape.serialized_bindings", "No ModularAvatarBlendshapeSync found in avatar prefab graph (may be absent on this avatar)", avatarRel, "ModularAvatarBlendshapeSync");
            if (shapeDocs.Count > 0)
                report.Info("blendshape.shape_changer", shapeDocs.Count + " ModularAvatarShapeChanger component(s), " + shapeNames.Count + " shape(s) serialized in m_shapes: " + PyListRepr(shapeNames.Take(10)), avatarRel, "ModularAvatarShapeChanger.m_shapes");

            var resultJson = options.ResultJson ?? "";
            if (resultJson.Length > 0) {
                var rp = resultJson;
                if (rp.StartsWith("~", StringComparison.Ordinal)) rp = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile) + rp.Substring(1);
                if (!Path.IsPathRooted(rp)) rp = Path.Combine(project.Root, rp);
                if (!File.Exists(rp)) {
                    report.Fail("qa.result_json", "result JSON not found: " + rp, rp);
                } else {
                    Dictionary<string, object> res = null;
                    try {
                        res = MiniJson.Parse(File.ReadAllText(rp, Encoding.UTF8)) as Dictionary<string, object>;
                    } catch (Exception ex) {
                        report.Fail("qa.result_json", "result JSON parse failed: " + ex.Message, rp);
                    }
                    if (res != null && res.Count > 0) {
                        var rpath = project.Rel(rp);
                        var qaStatus = MiniJson.GetString(res, "visual_qa_status");
                        var state = MiniJson.GetString(res, "state");
                        var checks = MiniJson.GetObjectList(res, "visual_qa_checks");
                        var critical = checks.Where(c => MiniJson.GetString(c, "severity").ToLowerInvariant() == "critical").ToList();
                        var bsIssues = checks.Where(c => MiniJson.GetString(c, "code").StartsWith("blendshape_", StringComparison.Ordinal)).ToList();
                        if (critical.Count > 0)
                            report.Fail("qa.visual_checks", "result has " + critical.Count + " critical visual_qa_checks: " + PyListRepr(critical.Take(8).Select(c => MiniJson.GetString(c, "code"))), rpath, "visual_qa_checks");
                        else
                            report.Passed("qa.visual_checks", "result has no critical visual_qa_checks (checks=" + checks.Count + ", blendshape_checks=" + PyListRepr(bsIssues.Take(6).Select(c => MiniJson.GetString(c, "code"))) + ")", rpath, "visual_qa_checks");
                        if (qaStatus == "passed")
                            report.Warn("qa.preview_only", "visual_qa_status=passed is 4-angle full-body preview QA; it is NOT proof of final NDMF-applied blendshape sync or Face Emo menu/expression behavior in VRChat", rpath, "visual_qa_status");
                        else if (qaStatus.Length > 0)
                            report.Warn("qa.preview_only", "visual_qa_status=" + qaStatus + "; do not treat preview as final-device proof", rpath, "visual_qa_status");
                        if (state.Length > 0 && state != "cau_registered")
                            report.Warn("qa.state", "result state=" + state + ", expected cau_registered for upload-ready output", rpath, "state");
                        var outPath = MiniJson.GetString(res, "output_prefab_path");
                        if (outPath.Length > 0 && outPath != avatarRel)
                            report.Fail("qa.output_match", "result output_prefab_path=" + outPath + " does not match checked prefab " + avatarRel, rpath, "output_prefab_path");
                        var sha = MiniJson.GetString(res, "output_sha256");
                        if (sha.Length > 0) {
                            var h = Sha256File(project.FullPath(avatarRel));
                            if (!string.Equals(h, sha, StringComparison.OrdinalIgnoreCase))
                                report.Fail("qa.output_hash", "prefab sha256 " + h + " != result output_sha256 " + sha + " (checked prefab differs from QA/upload target)", avatarRel, "output_sha256");
                            else
                                report.Passed("qa.output_hash", "prefab sha256 matches result output_sha256 (" + h.Substring(0, 16) + "...)", avatarRel, "output_sha256");
                        }
                        var errs = MiniJson.GetArray(res, "validation_errors");
                        if (errs.Count > 0)
                            report.Warn("qa.validation_errors", "result.validation_errors non-empty: " + MiniJson.ReprList(errs.Take(6)), rpath, "validation_errors");
                    }
                }
            } else {
                report.Warn("qa.preview_only", "No --result-json provided; visual_qa_status/4-angle QA evidence and final-build consistency are unverified by this run. A preview pass must not be treated as final NDMF/VRChat proof.", avatarRel);
            }
            report.Warn("vrchat.human_gate", "VRChat runtime menu/expression/gesture/blendshape behavior is NOT machine-verifiable here; run VRCHAT_HUMAN_CHECK.md on a real client.", avatarRel);
            return report;
        }

        static string ParentDir(string rel) {
            var idx = rel.LastIndexOf('/');
            return idx < 0 ? "" : rel.Substring(0, idx);
        }

        static string Sha256File(string path) {
            using (var sha = SHA256.Create())
            using (var stream = File.OpenRead(path)) {
                var hash = sha.ComputeHash(stream);
                var sb = new StringBuilder(hash.Length * 2);
                foreach (var b in hash) sb.Append(b.ToString("x2", CultureInfo.InvariantCulture));
                return sb.ToString();
            }
        }

        sealed class PrecheckError : Exception {
            public PrecheckError(string message) : base(message) { }
        }

        public static FaceEmoPrecheckResult Check(FaceEmoPrecheckOptions options) {
            var result = new FaceEmoPrecheckResult();
            var rootText = options.ProjectRoot ?? "";
            if (rootText.StartsWith("~", StringComparison.Ordinal)) rootText = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile) + rootText.Substring(1);
            if (!Path.IsPathRooted(rootText)) rootText = Path.Combine(Directory.GetCurrentDirectory(), rootText);
            string root;
            try { root = Path.GetFullPath(rootText); } catch (Exception ex) {
                result.Error = "ValueError: " + ex.Message;
                return result;
            }
            if (!Directory.Exists(root) || !Directory.Exists(Path.Combine(root, "Assets"))) {
                result.Error = "Unity project root with Assets/ not found: " + root;
                return result;
            }
            result.ProjectRoot = root;
            try {
                var project = new UnityProject(root);
                var report = BuildReport(project, options);
                result.Findings = report.Items;
                result.PassCount = report.Count("PASS");
                result.WarnCount = report.Count("WARN");
                result.FailCount = report.Count("FAIL");
                result.SummaryLine = "SUMMARY: PASS=" + result.PassCount + " WARN=" + result.WarnCount + " FAIL=" + result.FailCount + " -> " + (result.FailCount > 0 ? "FAIL" : "OK");
                result.ExitCode = result.FailCount > 0 ? 1 : 0;
                var avatar = options.AvatarPrefab ?? "";
                if (avatar.Length > 0) result.AvatarPrefab = avatar.Replace('\\', '/');
                foreach (var f in report.Items) {
                    if (f.Check == "avatar-prefab" && f.Level == "INFO" && f.File.Length > 0) { result.AvatarPrefab = f.File; break; }
                }
                return result;
            } catch (PrecheckError ex) {
                result.Error = ex.Message;
                result.ExitCode = 2;
                return result;
            } catch (Exception ex) {
                result.Error = ex.GetType().Name + ": " + ex.Message;
                result.ExitCode = 2;
                return result;
            }
        }

        public static string FormatText(FaceEmoPrecheckResult result) {
            var sb = new StringBuilder();
            if (!string.IsNullOrEmpty(result.Error)) {
                sb.AppendLine("[ERROR] " + result.Error);
                return sb.ToString();
            }
            foreach (var f in result.Findings) {
                var loc = "";
                if (!string.IsNullOrEmpty(f.File)) loc = " [" + f.File + (string.IsNullOrEmpty(f.Field) ? "" : ":" + f.Field) + "]";
                sb.AppendLine("[" + f.Level + "] " + f.Check + ": " + f.Detail + loc);
            }
            sb.AppendLine();
            sb.AppendLine(result.SummaryLine);
            return sb.ToString();
        }

        public static string FormatJson(FaceEmoPrecheckResult result) {
            var sb = new StringBuilder();
            sb.AppendLine("{");
            sb.AppendLine("  \"findings\": [");
            for (var i = 0; i < result.Findings.Count; i++) {
                var f = result.Findings[i];
                sb.Append("    {\"level\": ").Append(MiniJson.Quote(f.Level))
                  .Append(", \"check\": ").Append(MiniJson.Quote(f.Check))
                  .Append(", \"detail\": ").Append(MiniJson.Quote(f.Detail))
                  .Append(", \"file\": ").Append(MiniJson.Quote(f.File))
                  .Append(", \"field\": ").Append(MiniJson.Quote(f.Field)).Append("}")
                  .AppendLine(i + 1 < result.Findings.Count ? "," : "");
            }
            sb.AppendLine("  ]");
            sb.AppendLine("}");
            if (!string.IsNullOrEmpty(result.SummaryLine)) {
                sb.AppendLine();
                sb.AppendLine(result.SummaryLine);
            }
            return sb.ToString();
        }

        // CLI-compatible entry point used by the standalone test harness.
        public static int RunCli(string[] args) {
            var options = new FaceEmoPrecheckOptions();
            var project = "";
            for (var i = 0; i < args.Length; i++) {
                var a = args[i];
                switch (a) {
                    case "--project": project = i + 1 < args.Length ? args[++i] : ""; break;
                    case "--avatar-prefab": options.AvatarPrefab = i + 1 < args.Length ? args[++i] : ""; break;
                    case "--selection-id": options.SelectionId = i + 1 < args.Length ? args[++i] : ""; break;
                    case "--expect-expression": if (i + 1 < args.Length) options.ExpectExpressions.Add(args[++i]); break;
                    case "--require-registered": options.RequireRegistered = true; break;
                    case "--validate-target-avatar-path": options.ValidateTargetAvatarPath = true; break;
                    case "--distinguish-default-shell": options.DistinguishDefaultShell = true; break;
                    case "--result-json": options.ResultJson = i + 1 < args.Length ? args[++i] : ""; break;
                    case "--json": options.EmitJson = true; break;
                    default:
                        if (!a.StartsWith("-", StringComparison.Ordinal) && project.Length == 0) project = a;
                        break;
                }
            }
            options.ProjectRoot = project;
            if (project.Length == 0) {
                Console.WriteLine("[ERROR] project root is required");
                return 2;
            }
            var result = Check(options);
            if (!string.IsNullOrEmpty(result.Error)) {
                Console.WriteLine("[ERROR] " + result.Error);
                return 2;
            }
            Console.Write(options.EmitJson ? FormatJson(result) : FormatText(result));
            return result.ExitCode;
        }

        // Japanese explanation for blocking findings, shown to users in GUI/CLI.
        public static string JapaneseGuidance(FaceEmoPrecheckFinding finding) {
            var check = finding.Check ?? "";
            string message;
            if (check == "faceemo.launcher") message = "Face Emoランチャー (FaceEmoLauncherComponent) が見つかりません";
            else if (check == "faceemo.launcher.duplicate") message = "Face Emoランチャーが重複しています。1個だけにしてください";
            else if (check == "faceemo.av3setting.targetavatar_path") message = "Face Emoの対象アバター設定 (AV3Setting.TargetAvatarPath) が保存Variantのルート名と一致しません";
            else if (check.StartsWith("faceemo.project", StringComparison.Ordinal)) message = "FaceEmoProjectアセットを特定できません";
            else if (check.StartsWith("faceemo.menu", StringComparison.Ordinal)) message = "FaceEmoProjectのメニュー情報 (SerializableMenu) が壊れています";
            else if (check.StartsWith("faceemo.av3setting", StringComparison.Ordinal)) message = "Face Emoの対象アバター設定 (AV3Setting.TargetAvatar) が不正です";
            else if (check == "faceemo.marootprefab") message = "Face Emo生成Prefabの参照 (MARootObjectPrefab) を解決できません";
            else if (check == "prefab.targetavatar") message = "Face Emoの対象アバター参照 (TargetAvatar) を出力Prefabの親チェーンから解決できません";
            else if (check == "prefab.menu_repository") message = "Face Emoのメニュー参照 (MenuRepositoryComponent.SerializableMenu) が不正です";
            else if (check == "prefab.faceemoprefab") message = "出力Prefabに生成済みFaceEmoPrefabが含まれていません";
            else if (check == "faceemoprefab") message = "生成済みFaceEmoPrefabを検査できません";
            else if (check == "faceemoprefab.merge_animator") message = "FaceEmoPrefabのModularAvatarMergeAnimatorがFXコントローラーに正しく接続されていません";
            else if (check == "faceemoprefab.menu_installer") message = "FaceEmoPrefabのModularAvatarMenuInstallerがExMenuに正しく接続されていません";
            else if (check == "faceemoprefab.parameters") message = "FaceEmoPrefabのModularAvatarParametersがありません（または空です）";
            else if (check.StartsWith("exmenu.", StringComparison.Ordinal)) {
                if (check == "exmenu.registered_export") message = "登録済み表情 (Registered) が生成ExMenuに反映されていません";
                else if (check == "exmenu.expression") message = "期待する表情が生成ExMenuにありません";
                else message = "生成ExMenu (ExpressionsMenu) の構成が不正です";
            } else if (check.StartsWith("fx.", StringComparison.Ordinal)) {
                if (check == "fx.write_defaults") message = "生成FXコントローラーでWrite Defaultsが混在しています（ON/OFFを統一してください）";
                else if (check == "fx.parameters") message = "生成FXコントローラーにパラメータが定義されていません";
                else if (check == "fx.states") message = "生成FXコントローラーにステートがありません";
                else if (check == "fx.layers") message = "生成FXコントローラーにレイヤーがありません";
                else message = "生成FXコントローラーの参照または内容が不正です";
            } else if (check == "menu.registered.nonempty") message = "Face Emoの登録済み表情 (Registered) が空です";
            else if (check == "menu.expression.source_fx_imported") message = "元FXのジェスチャー表情がFace Emoに取り込まれていません（Neutralのみの自動初期化では元の表情がDEFAULT FACEに上書きされます）";
            else if (check == "menu.expression.registered") message = "登録した表情がFace EmoのRegisteredに正しく登録されていません（Unregisteredのみ、またはアニメーション未設定）";
            else if (check == "menu.parameters.defined") message = "生成ExMenuのパラメータがFXコントローラー/MA Parametersに定義されていません";
            else if (check.StartsWith("menu.", StringComparison.Ordinal)) message = "Face Emoのメニュー構造 (SerializableMenu) が不正です";
            else if (check == "blendshape.serialized_bindings") message = "ModularAvatarBlendshapeSyncのシリアライズ内容が不正です（Blendshape項目が欠落）";
            else if (check == "qa.visual_checks") message = "結果JSONに致命的なvisual QA項目があります";
            else if (check == "qa.output_hash") message = "出力Prefabのハッシュが結果JSONと一致しません（古い結果または別ファイルを検査しています）";
            else if (check == "qa.output_match") message = "結果JSONの出力Prefabパスが検査対象と一致しません";
            else if (check == "qa.result_json") message = "結果JSONを読み込めません";
            else message = "Face Emo事前チェックで不合格項目が見つかりました";
            return message;
        }

        public static string FindingTarget(FaceEmoPrecheckFinding finding) {
            if (string.IsNullOrEmpty(finding.File)) return "";
            return finding.File + (string.IsNullOrEmpty(finding.Field) ? "" : ":" + finding.Field);
        }
    }

    static class MiniJson {
        public static object Parse(string text) {
            var i = 0;
            SkipWs(text, ref i);
            var value = ParseValue(text, ref i);
            SkipWs(text, ref i);
            if (i != text.Length) throw new FormatException("Trailing characters in JSON");
            return value;
        }

        static void SkipWs(string s, ref int i) {
            while (i < s.Length && (s[i] == ' ' || s[i] == '\t' || s[i] == '\r' || s[i] == '\n')) i++;
        }

        static object ParseValue(string s, ref int i) {
            SkipWs(s, ref i);
            if (i >= s.Length) throw new FormatException("Unexpected end of JSON");
            var c = s[i];
            if (c == '{') {
                i++;
                var obj = new Dictionary<string, object>();
                SkipWs(s, ref i);
                if (i < s.Length && s[i] == '}') { i++; return obj; }
                while (true) {
                    SkipWs(s, ref i);
                    if (i >= s.Length || s[i] != '"') throw new FormatException("Expected string key");
                    var key = ParseString(s, ref i);
                    SkipWs(s, ref i);
                    if (i >= s.Length || s[i] != ':') throw new FormatException("Expected ':'");
                    i++;
                    obj[key] = ParseValue(s, ref i);
                    SkipWs(s, ref i);
                    if (i < s.Length && s[i] == ',') { i++; continue; }
                    if (i < s.Length && s[i] == '}') { i++; return obj; }
                    throw new FormatException("Expected ',' or '}'");
                }
            }
            if (c == '[') {
                i++;
                var arr = new List<object>();
                SkipWs(s, ref i);
                if (i < s.Length && s[i] == ']') { i++; return arr; }
                while (true) {
                    arr.Add(ParseValue(s, ref i));
                    SkipWs(s, ref i);
                    if (i < s.Length && s[i] == ',') { i++; continue; }
                    if (i < s.Length && s[i] == ']') { i++; return arr; }
                    throw new FormatException("Expected ',' or ']'");
                }
            }
            if (c == '"') return ParseString(s, ref i);
            if (string.CompareOrdinal(s, i, "true", 0, 4) == 0) { i += 4; return true; }
            if (string.CompareOrdinal(s, i, "false", 0, 5) == 0) { i += 5; return false; }
            if (string.CompareOrdinal(s, i, "null", 0, 4) == 0) { i += 4; return null; }
            var start = i;
            while (i < s.Length && "-+0123456789.eE".IndexOf(s[i]) >= 0) i++;
            if (i == start) throw new FormatException("Unexpected character in JSON");
            if (!double.TryParse(s.Substring(start, i - start), NumberStyles.Float, CultureInfo.InvariantCulture, out var number))
                throw new FormatException("Invalid number in JSON");
            return number;
        }

        static string ParseString(string s, ref int i) {
            if (s[i] != '"') throw new FormatException("Expected string");
            i++;
            var sb = new StringBuilder();
            while (i < s.Length) {
                var c = s[i++];
                if (c == '"') return sb.ToString();
                if (c != '\\') { sb.Append(c); continue; }
                if (i >= s.Length) throw new FormatException("Bad escape");
                var e = s[i++];
                switch (e) {
                    case '"': sb.Append('"'); break;
                    case '\\': sb.Append('\\'); break;
                    case '/': sb.Append('/'); break;
                    case 'b': sb.Append('\b'); break;
                    case 'f': sb.Append('\f'); break;
                    case 'n': sb.Append('\n'); break;
                    case 'r': sb.Append('\r'); break;
                    case 't': sb.Append('\t'); break;
                    case 'u':
                        if (i + 4 > s.Length) throw new FormatException("Bad unicode escape");
                        sb.Append((char)int.Parse(s.Substring(i, 4), NumberStyles.HexNumber, CultureInfo.InvariantCulture));
                        i += 4;
                        break;
                    default: throw new FormatException("Bad escape");
                }
            }
            throw new FormatException("Unterminated string");
        }

        public static string GetString(Dictionary<string, object> obj, string key) {
            if (obj != null && obj.TryGetValue(key, out var value) && value is string s) return s;
            return "";
        }

        public static List<object> GetArray(Dictionary<string, object> obj, string key) {
            if (obj != null && obj.TryGetValue(key, out var value) && value is List<object> list) return list;
            return new List<object>();
        }

        public static List<Dictionary<string, object>> GetObjectList(Dictionary<string, object> obj, string key) {
            return GetArray(obj, key).OfType<Dictionary<string, object>>().ToList();
        }

        public static string Quote(string value) {
            var sb = new StringBuilder();
            sb.Append('"');
            foreach (var c in value ?? "") {
                switch (c) {
                    case '"': sb.Append("\\\""); break;
                    case '\\': sb.Append("\\\\"); break;
                    case '\n': sb.Append("\\n"); break;
                    case '\r': sb.Append("\\r"); break;
                    case '\t': sb.Append("\\t"); break;
                    default:
                        if (c < 32) sb.Append("\\u").Append(((int)c).ToString("x4", CultureInfo.InvariantCulture));
                        else sb.Append(c);
                        break;
                }
            }
            sb.Append('"');
            return sb.ToString();
        }

        public static string ReprList(IEnumerable<object> items) {
            var parts = new List<string>();
            foreach (var item in items) {
                if (item is string s) parts.Add("'" + s.Replace("\\", "\\\\").Replace("'", "\\'") + "'");
                else if (item == null) parts.Add("None");
                else if (item is bool b) parts.Add(b ? "True" : "False");
                else parts.Add(Convert.ToString(item, CultureInfo.InvariantCulture));
            }
            return "[" + string.Join(", ", parts) + "]";
        }
    }
}
