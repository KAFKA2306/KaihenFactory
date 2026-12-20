using System;
using System.Collections.Generic;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

namespace KaihenFactory {
    // Item 203: single deterministic naming contract shared with the Python
    // (kaihen.py) and Rust (kaihen_runtime/naming.rs) implementations. Keep the
    // algorithm byte-for-byte equivalent: sanitize segments, join avatar and
    // outfits in selection order with '_', truncate with a SHA-256 suffix when
    // longer than 80 code points, and disambiguate collisions with _2, _3, ...
    public static class KaihenNaming {
        public const int MaxNameChars = 80;
        public const int HashChars = 8;
        public const string AvatarFallback = "Avatar";
        public const string OutfitFallback = "Outfit";
        public const string PrefabDirectory = "Assets/KaihenFactory/Prefabs";

        public static bool IsValidDisplaySegment(string raw) {
            return !string.IsNullOrWhiteSpace(raw) && SanitizeSegment(raw, "").Length > 0;
        }
        static readonly Regex UuidPattern = new Regex(
            "[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}",
            RegexOptions.Compiled);
        static readonly string[] ReservedWindowsNames = {
            "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
            "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
        };

        static bool IsForbiddenCodePoint(int cp) {
            if (cp == '<' || cp == '>' || cp == ':' || cp == '"' || cp == '/' || cp == '\\' ||
                cp == '|' || cp == '?' || cp == '*') return true;
            return cp < 0x20 || (cp >= 0x7F && cp <= 0x9F);
        }

        static bool IsSpaceLikeCodePoint(int cp) {
            return cp == ' ' || cp == '\t' || cp == '\n' || cp == '\r' ||
                cp == 0x0B || cp == 0x0C || cp == 0xA0 || cp == 0x3000;
        }

        static List<string> SplitCodePoints(string value) {
            var tokens = new List<string>();
            if (string.IsNullOrEmpty(value)) return tokens;
            for (var i = 0; i < value.Length; i++) {
                var ch = value[i];
                if (char.IsHighSurrogate(ch) && i + 1 < value.Length && char.IsLowSurrogate(value[i + 1])) {
                    tokens.Add(value.Substring(i, 2));
                    i++;
                } else {
                    tokens.Add(ch.ToString());
                }
            }
            return tokens;
        }

        static int CodePointOfToken(string token) {
            if (token.Length == 2) return char.ConvertToUtf32(token[0], token[1]);
            return token[0];
        }

        static string TokenForCodePoint(int cp) {
            if (cp <= 0xFFFF) return ((char)cp).ToString();
            return char.ConvertFromUtf32(cp);
        }

        public static int CharCount(string value) {
            return SplitCodePoints(value ?? "").Count;
        }

        static string TruncateCodePoints(string value, int maxChars) {
            var tokens = SplitCodePoints(value ?? "");
            if (tokens.Count <= maxChars) return value ?? "";
            return string.Concat(tokens.Take(maxChars));
        }

        static string TrimTrailingSeparators(string value) {
            return (value ?? "").TrimEnd('_', '.');
        }

        public static string SanitizeSegment(string raw, string fallback) {
            var output = new StringBuilder();
            var lastUnderscore = false;
            // Item 203: never leak internal random UUIDs into user-facing names.
            var scrubbed = UuidPattern.Replace(raw ?? "", "_");
            foreach (var token in SplitCodePoints(scrubbed)) {
                var cp = CodePointOfToken(token);
                var mapped = IsForbiddenCodePoint(cp) || IsSpaceLikeCodePoint(cp) ? "_" : token;
                if (mapped == "_") {
                    if (!lastUnderscore) {
                        output.Append('_');
                        lastUnderscore = true;
                    }
                } else {
                    output.Append(mapped);
                    lastUnderscore = false;
                }
            }
            var cleaned = output.ToString().Trim('_', '.');
            if (cleaned.Length == 0) return fallback;
            if (ReservedWindowsNames.Any(r => string.Equals(r, cleaned, StringComparison.OrdinalIgnoreCase))) {
                return cleaned + "_";
            }
            return cleaned;
        }

        public static string ShortHash(string value) {
            using (var sha = SHA256.Create()) {
                var digest = sha.ComputeHash(Encoding.UTF8.GetBytes(value ?? ""));
                var hex = BitConverter.ToString(digest).Replace("-", "").ToLowerInvariant();
                return hex.Substring(0, Math.Min(HashChars, hex.Length));
            }
        }

        public static string SystematicName(string avatarName, IEnumerable<string> itemNames) {
            var segments = new List<string> { SanitizeSegment(avatarName ?? "", AvatarFallback) };
            if (itemNames != null) {
                foreach (var item in itemNames) segments.Add(SanitizeSegment(item ?? "", OutfitFallback));
            }
            var joined = string.Join("_", segments);
            if (CharCount(joined) <= MaxNameChars) return joined;
            var prefixLen = MaxNameChars - 1 - HashChars;
            var prefix = TrimTrailingSeparators(TruncateCodePoints(joined, prefixLen));
            if (prefix.Length == 0) prefix = AvatarFallback;
            return prefix + "_" + ShortHash(joined);
        }

        static string AppendCollisionSuffix(string baseName, long index) {
            var suffix = "_" + index.ToString(System.Globalization.CultureInfo.InvariantCulture);
            var suffixLen = CharCount(suffix);
            if (CharCount(baseName) + suffixLen <= MaxNameChars) return baseName + suffix;
            var keep = Math.Max(0, MaxNameChars - suffixLen);
            var prefix = TrimTrailingSeparators(TruncateCodePoints(baseName, keep));
            if (prefix.Length == 0) prefix = AvatarFallback;
            return prefix + suffix;
        }

        public static string Disambiguate(string baseName, IEnumerable<string> existingNames) {
            var taken = new HashSet<string>(StringComparer.Ordinal);
            if (existingNames != null) {
                foreach (var name in existingNames) {
                    if (name == null) continue;
                    taken.Add(name.ToLowerInvariant());
                }
            }
            if (!taken.Contains((baseName ?? "").ToLowerInvariant())) return baseName ?? "";
            for (long index = 2; ; index++) {
                var candidate = AppendCollisionSuffix(baseName ?? "", index);
                if (!taken.Contains(candidate.ToLowerInvariant())) return candidate;
            }
        }

        public static string Resolve(string avatarName, IEnumerable<string> itemNames, IEnumerable<string> existingNames) {
            return Disambiguate(SystematicName(avatarName, itemNames), existingNames);
        }

        public static bool IsValidResolvedName(string candidate, string baseName) {
            if (candidate == baseName) return true;
            for (long index = 2; index < 10000; index++) {
                if (candidate == AppendCollisionSuffix(baseName, index)) return true;
            }
            return false;
        }

        public static string PrefabPathForOutputName(string outputName) {
            return PrefabDirectory + "/" + outputName + ".prefab";
        }

        public static bool IsValidPrefabPath(string path) {
            var prefix = PrefabDirectory + "/";
            if (string.IsNullOrEmpty(path) || !path.StartsWith(prefix, StringComparison.Ordinal) ||
                !path.EndsWith(".prefab", StringComparison.Ordinal) || path.IndexOf('\\') >= 0)
                return false;
            var rest = path.Substring(prefix.Length);
            if (rest.Length == 0 || rest == ".prefab") return false;
            foreach (var part in rest.Split('/')) {
                if (part.Length == 0 || part == "." || part == "..") return false;
            }
            return true;
        }
    }
}
