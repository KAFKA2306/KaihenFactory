using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using UnityEditor;
using UnityEngine;

namespace KaihenFactory {
    // Deterministic shape-key synchronization, default-zero handling, and
    // pre-upload consistency validation shared by Batch.cs and tests.
    public static class KaihenBlendshape {
        public const float ActiveTolerance = 1.0f;

        static readonly Regex LeadingParen = new Regex(@"^\s*\(([^)]*)\)\s*", RegexOptions.Compiled);
        static readonly HashSet<string> ProtectedBodyResetTokens = new HashSet<string>(StringComparer.OrdinalIgnoreCase) {
            "viseme", "eye", "eyes", "eyebrow", "eyebrows", "eyelash", "eyelashes", "eyelid", "eyelids",
            "brow", "brows", "mouth", "lip", "lips", "blink", "wink", "smile", "face",
            "expression", "joy", "angry", "sorrow", "fun", "surprise", "surprised",
            "finger", "fingers", "nail", "nails", "ear", "ears", "tail", "tails", "horn", "horns", "wing", "wings",
        };

        public sealed class SyncBinding {
            public GameObject outfitRoot;
            public SkinnedMeshRenderer localRenderer;
            public string localShape = "";
            public string referenceShape = "";
            public SkinnedMeshRenderer referenceRenderer;
            public int localIndex = -1;
            public int referenceIndex = -1;
            public float[] remapIn;
            public float[] remapOut;
            public bool remapIdentity = true;

            public float MapWeight(float sourceWeight) {
                if (remapIdentity || remapIn == null || remapOut == null || remapIn.Length < 2 || remapIn.Length != remapOut.Length)
                    return sourceWeight;
                if (sourceWeight <= remapIn[0]) return remapOut[0];
                var last = remapIn.Length - 1;
                if (sourceWeight >= remapIn[last]) return remapOut[last];
                for (var i = 0; i < last; i++) {
                    if (sourceWeight > remapIn[i + 1]) continue;
                    var span = remapIn[i + 1] - remapIn[i];
                    if (Mathf.Abs(span) < 0.0001f) return remapOut[i + 1];
                    var t = (sourceWeight - remapIn[i]) / span;
                    return Mathf.Lerp(remapOut[i], remapOut[i + 1], t);
                }
                return remapOut[last];
            }
        }

        public sealed class ConsistencyIssue {
            public string code = "";
            public string severity = "critical";
            public string summary = "";
            public string metric = "";
        }

        sealed class OutfitShape {
            public GameObject outfit;
            public SkinnedMeshRenderer smr;
            public string name = "";
            public int index;
            public float weight;
            public bool active;
        }

        sealed class BodyShape {
            public SkinnedMeshRenderer smr;
            public string name = "";
            public int index;
            public float weight;
            public bool active;
        }

        public static string NormalizeBlendShapeKey(string raw) {
            if (string.IsNullOrWhiteSpace(raw)) return string.Empty;
            var s = LeadingParen.Replace(raw.Trim(), string.Empty);
            var sb = new StringBuilder(s.Length);
            foreach (var ch in s) {
                if (char.IsLetterOrDigit(ch)) sb.Append(char.ToLowerInvariant(ch));
            }
            return sb.ToString();
        }

        public static string BraMode(string raw) {
            if (string.IsNullOrWhiteSpace(raw)) return string.Empty;
            var m = LeadingParen.Match(raw.Trim());
            if (!m.Success) return string.Empty;
            var tag = m.Groups[1].Value.ToLowerInvariant();
            if (tag.Contains("wear")) return "wear";
            if (tag.Contains("no") && tag.Contains("bra")) return "nobra";
            return string.Empty;
        }

        static bool IsModeScopedShape(string raw) {
            var norm = NormalizeBlendShapeKey(raw);
            return norm.Contains("breast") || norm.Contains("nipple") || norm.Contains("bust");
        }

        // Keeps (Wear bra)/(No bra) distinct for chest/nipple shapes so a body
        // shape and an outfit shape of the other bra mode never cross-match.
        public static string CanonicalBlendShapeKey(string raw) {
            var mode = BraMode(raw);
            var norm = NormalizeBlendShapeKey(raw);
            if (norm.Length == 0) return string.Empty;
            if (mode.Length == 0 && !IsModeScopedShape(raw)) return norm;
            return (mode.Length == 0 ? "" : mode + ":") + norm;
        }

        public static bool NamesEquivalent(string a, string b) {
            if (string.IsNullOrWhiteSpace(a) || string.IsNullOrWhiteSpace(b)) return false;
            if (string.Equals(a.Trim(), b.Trim(), StringComparison.Ordinal)) return true;
            var an = NormalizeBlendShapeKey(a);
            if (an.Length == 0 || !string.Equals(an, NormalizeBlendShapeKey(b), StringComparison.Ordinal)) return false;
            var am = BraMode(a);
            var bm = BraMode(b);
            if (am.Length > 0 && bm.Length > 0 && !string.Equals(am, bm, StringComparison.Ordinal)) return false;
            return true;
        }

        public static bool IsProtectedNonBodyBlendshape(string bsName) {
            if (string.IsNullOrWhiteSpace(bsName)) return true;
            if (bsName.Contains("---")) return true;
            if (bsName.StartsWith("vrc.", StringComparison.OrdinalIgnoreCase)) return true;
            var separated = Regex.Replace(bsName, "([a-z])([A-Z])", "$1 $2");
            foreach (var tok in Regex.Split(separated, @"[^A-Za-z]+")) {
                if (!string.IsNullOrEmpty(tok) && ProtectedBodyResetTokens.Contains(tok)) return true;
            }
            return false;
        }

        public static bool IsSizeShape(string raw) {
            if (string.IsNullOrWhiteSpace(raw)) return false;
            var norm = NormalizeBlendShapeKey(raw);
            if (norm.Length == 0) return false;
            var low = raw.ToLowerInvariant();
            return low.Contains("breast") || low.Contains("bust") || low.Contains("nipple") ||
                   norm == "bellybig" || norm == "waistwide" || norm == "thighsmall" ||
                   norm == "hipbig" || norm == "hipslim" || norm == "waistslim" || norm == "waistthin" || norm == "waistcorset" ||
                   norm.StartsWith("footheel", StringComparison.Ordinal) ||
                   norm == "pantysqueeze" || norm == "socksqueeze" || norm == "gartersqueeze" ||
                   norm == "cuffshrink" || norm == "sleevethick" ||
                   low.Contains("leg_slim") || low.Contains("leg_fat") || low.Contains("hutomomo");
        }

        static string GetString(SerializedProperty el, string name) {
            var p = el.FindPropertyRelative(name);
            return p != null && p.propertyType == SerializedPropertyType.String ? (p.stringValue ?? "") : "";
        }

        static void ReadRemapCurve(SerializedProperty el, SyncBinding binding) {
            binding.remapIn = new[] { 0f, 100f };
            binding.remapOut = new[] { 0f, 100f };
            binding.remapIdentity = true;
            var valid = el.FindPropertyRelative("RemapCurveIsValid");
            if (valid != null && !valid.boolValue) return;
            var curve = el.FindPropertyRelative("RemapCurve");
            var keys = curve != null ? curve.FindPropertyRelative("m_Curve") : null;
            if (keys == null || !keys.isArray || keys.arraySize < 2) return;
            var xs = new List<float>(keys.arraySize);
            var ys = new List<float>(keys.arraySize);
            for (var i = 0; i < keys.arraySize; i++) {
                var key = keys.GetArrayElementAtIndex(i);
                var t = key.FindPropertyRelative("time");
                var v = key.FindPropertyRelative("value");
                if (t == null || v == null) continue;
                xs.Add(t.floatValue);
                ys.Add(v.floatValue);
            }
            if (xs.Count < 2) return;
            // Serialized curves are time ordered; keep defensive ordering anyway.
            var pairs = xs.Zip(ys, (x, y) => new KeyValuePair<float, float>(x, y)).OrderBy(p => p.Key).ToArray();
            binding.remapIn = pairs.Select(p => p.Key).ToArray();
            binding.remapOut = pairs.Select(p => p.Value).ToArray();
            binding.remapIdentity = binding.remapIn.Length == 2 &&
                Mathf.Abs(binding.remapIn[0]) < 0.0001f && Mathf.Abs(binding.remapIn[1] - 100f) < 0.0001f &&
                Mathf.Abs(binding.remapOut[0]) < 0.0001f && Mathf.Abs(binding.remapOut[1] - 100f) < 0.0001f;
        }

        static GameObject ResolveAvatarObject(GameObject root, SerializedProperty refProp) {
            if (root == null || refProp == null) return null;
            var targetProp = refProp.FindPropertyRelative("targetObject");
            var target = targetProp != null ? targetProp.objectReferenceValue as GameObject : null;
            if (target != null && (target == root || target.transform.IsChildOf(root.transform))) return target;
            var pathProp = refProp.FindPropertyRelative("referencePath");
            var path = pathProp != null ? (pathProp.stringValue ?? "") : "";
            if (string.IsNullOrEmpty(path)) return null;
            if (path == "$$$AVATAR_ROOT$$$") return root;
            var found = root.transform.Find(path);
            return found != null ? found.gameObject : null;
        }

        public static List<SyncBinding> ReadSyncBindings(GameObject root, GameObject outfit) {
            var result = new List<SyncBinding>();
            if (root == null || outfit == null) return result;
            foreach (var mb in outfit.GetComponentsInChildren<MonoBehaviour>(true)) {
                if (mb == null || mb.GetType().Name != "ModularAvatarBlendshapeSync") continue;
                var localRenderer = mb.GetComponent<SkinnedMeshRenderer>();
                if (localRenderer == null || localRenderer.sharedMesh == null) continue;
                var bindingsProp = new SerializedObject(mb).FindProperty("Bindings");
                if (bindingsProp == null || !bindingsProp.isArray) continue;
                for (var i = 0; i < bindingsProp.arraySize; i++) {
                    var el = bindingsProp.GetArrayElementAtIndex(i);
                    var referenceShape = GetString(el, "Blendshape");
                    if (string.IsNullOrWhiteSpace(referenceShape)) referenceShape = GetString(el, "ReferenceBlendshape");
                    var localShape = GetString(el, "LocalBlendshape");
                    if (string.IsNullOrWhiteSpace(localShape)) localShape = referenceShape;
                    if (string.IsNullOrWhiteSpace(referenceShape) || string.IsNullOrWhiteSpace(localShape)) continue;
                    var binding = new SyncBinding {
                        outfitRoot = outfit,
                        localRenderer = localRenderer,
                        localShape = localShape.Trim(),
                        referenceShape = referenceShape.Trim(),
                        localIndex = localRenderer.sharedMesh.GetBlendShapeIndex(localShape.Trim()),
                    };
                    var refMeshProp = el.FindPropertyRelative("ReferenceMesh");
                    var refObj = ResolveAvatarObject(root, refMeshProp);
                    if (refObj != null) {
                        var refSmr = refObj.GetComponent<SkinnedMeshRenderer>();
                        if (refSmr != null && refSmr.sharedMesh != null) {
                            var refIdx = refSmr.sharedMesh.GetBlendShapeIndex(binding.referenceShape);
                            if (refIdx >= 0) {
                                binding.referenceRenderer = refSmr;
                                binding.referenceIndex = refIdx;
                            }
                        }
                    }
                    ReadRemapCurve(el, binding);
                    result.Add(binding);
                }
            }
            return result;
        }

        public static HashSet<string> CollectShapeChangerShapeNames(GameObject outfit) {
            var names = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            if (outfit == null) return names;
            foreach (var mb in outfit.GetComponentsInChildren<MonoBehaviour>(true)) {
                if (mb == null || mb.GetType().Name != "ModularAvatarShapeChanger") continue;
                var so = new SerializedObject(mb);
                // MA 1.18 serializes the list as m_shapes; Shapes is the C# property.
                var shapes = so.FindProperty("m_shapes") ?? so.FindProperty("Shapes");
                if (shapes == null || !shapes.isArray) continue;
                for (var i = 0; i < shapes.arraySize; i++) {
                    var nm = shapes.GetArrayElementAtIndex(i)?.FindPropertyRelative("ShapeName")?.stringValue;
                    if (!string.IsNullOrWhiteSpace(nm)) names.Add(nm.Trim());
                }
            }
            return names;
        }

        static bool TryResolveReferenceWeight(GameObject root, SyncBinding binding, out float weight) {
            weight = 0f;
            if (root == null || binding == null || string.IsNullOrWhiteSpace(binding.referenceShape)) return false;
            var candidates = new List<SkinnedMeshRenderer>();
            if (binding.referenceRenderer != null && binding.referenceRenderer.sharedMesh != null)
                candidates.Add(binding.referenceRenderer);
            foreach (var smr in root.GetComponentsInChildren<SkinnedMeshRenderer>(true)) {
                if (smr == null || smr.sharedMesh == null || smr == binding.localRenderer) continue;
                if (binding.outfitRoot != null && smr.transform.IsChildOf(binding.outfitRoot.transform)) continue;
                if (!candidates.Contains(smr)) candidates.Add(smr);
            }
            foreach (var smr in candidates.OrderByDescending(r => r.name.IndexOf("body", StringComparison.OrdinalIgnoreCase) >= 0)) {
                var idx = smr.sharedMesh.GetBlendShapeIndex(binding.referenceShape);
                if (idx < 0) continue;
                binding.referenceRenderer = smr;
                binding.referenceIndex = idx;
                weight = smr.GetBlendShapeWeight(idx);
                return true;
            }
            return false;
        }

        static string ResolveMappedShapeName(string outfitShape, List<SyncBinding> bindings, out bool bound) {
            bound = false;
            foreach (var b in bindings) {
                if (!string.Equals(b.localShape, outfitShape, StringComparison.OrdinalIgnoreCase)) continue;
                bound = true;
                return b.referenceShape;
            }
            return outfitShape;
        }

        public static bool OutfitSupportsShape(
            string bodyShape, List<SyncBinding> bindings, IEnumerable<string> outfitShapeNames, out string supportDetail) {
            supportDetail = "";
            if (string.IsNullOrWhiteSpace(bodyShape)) return false;
            foreach (var b in bindings ?? new List<SyncBinding>()) {
                if (b == null || b.localIndex < 0) continue;
                if (!ShapesCrossMatch(bodyShape, b.referenceShape, false)) continue;
                supportDetail = $"sync:{b.localShape}<-{b.referenceShape}";
                return true;
            }
            var boundLocalNames = new HashSet<string>(
                (bindings ?? new List<SyncBinding>()).Where(b => b != null && !string.IsNullOrWhiteSpace(b.localShape)).Select(b => b.localShape),
                StringComparer.OrdinalIgnoreCase);
            foreach (var shapeName in outfitShapeNames ?? Enumerable.Empty<string>()) {
                if (string.IsNullOrWhiteSpace(shapeName)) continue;
                if (boundLocalNames.Contains(shapeName)) continue;
                if (!ShapesCrossMatch(bodyShape, shapeName, false)) continue;
                supportDetail = $"shape:{shapeName}";
                return true;
            }
            return false;
        }

        static List<BodyShape> CollectBodyShapes(GameObject root, IEnumerable<GameObject> outfits) {
            var list = new List<BodyShape>();
            if (root == null) return list;
            var outfitList = (outfits ?? Array.Empty<GameObject>()).Where(o => o != null).ToArray();
            foreach (var smr in root.GetComponentsInChildren<SkinnedMeshRenderer>(true)) {
                if (smr == null || smr.sharedMesh == null) continue;
                if (outfitList.Any(o => smr.transform.IsChildOf(o.transform))) continue;
                var active = smr.gameObject.activeInHierarchy && smr.enabled;
                var mesh = smr.sharedMesh;
                for (var i = 0; i < mesh.blendShapeCount; i++) {
                    var nm = mesh.GetBlendShapeName(i) ?? "";
                    if (string.IsNullOrWhiteSpace(nm)) continue;
                    list.Add(new BodyShape { smr = smr, name = nm, index = i, weight = smr.GetBlendShapeWeight(i), active = active });
                }
            }
            return list;
        }

        static List<OutfitShape> CollectOutfitShapes(IEnumerable<GameObject> outfits) {
            var list = new List<OutfitShape>();
            foreach (var outfit in (outfits ?? Array.Empty<GameObject>()).Where(o => o != null)) {
                foreach (var smr in outfit.GetComponentsInChildren<SkinnedMeshRenderer>(true)) {
                    if (smr == null || smr.sharedMesh == null) continue;
                    var active = smr.gameObject.activeInHierarchy && smr.enabled;
                    var mesh = smr.sharedMesh;
                    for (var i = 0; i < mesh.blendShapeCount; i++) {
                        var nm = mesh.GetBlendShapeName(i) ?? "";
                        if (string.IsNullOrWhiteSpace(nm)) continue;
                        list.Add(new OutfitShape {
                            outfit = outfit, smr = smr, name = nm, index = i,
                            weight = smr.GetBlendShapeWeight(i), active = active,
                        });
                    }
                }
            }
            return list;
        }

        static bool FindBodyWeightForOutfitShape(
            string outfitShape, List<BodyShape> bodyShapes, List<SyncBinding> bindings,
            out float weight, out string matchedBodyShape) {
            weight = 0f;
            matchedBodyShape = "";
            var mapped = ResolveMappedShapeName(outfitShape, bindings, out _);
            var mode = BraMode(mapped);
            var norm = NormalizeBlendShapeKey(mapped);
            if (norm.Length == 0) return false;
            var activeBody = bodyShapes.Where(b => b.active).ToList();
            if (activeBody.Count == 0) return false;

            // 1. Canonical identity (bra-mode aware).
            var canonicalMatches = activeBody.Where(b => string.Equals(CanonicalBlendShapeKey(b.name), CanonicalBlendShapeKey(mapped), StringComparison.Ordinal)).ToArray();
            if (canonicalMatches.Length > 0) {
                var best = canonicalMatches.OrderByDescending(b => b.weight).First();
                weight = canonicalMatches.Max(b => b.weight);
                matchedBodyShape = best.name;
                return true;
            }

            // 2. Unprefixed outfit shape may follow an unprefixed or legacy body shape with one mode.
            if (mode.Length == 0) {
                var baseMatches = activeBody.Where(b => string.Equals(NormalizeBlendShapeKey(b.name), norm, StringComparison.Ordinal)).ToArray();
                if (baseMatches.Length > 0) {
                    var best = baseMatches.OrderByDescending(b => b.weight).First();
                    weight = baseMatches.Max(b => b.weight);
                    matchedBodyShape = best.name;
                    return true;
                }
            }
            return false;
        }

        public static void FinalizeOutfitBlendshapes(
            GameObject root, IEnumerable<GameObject> outfits, Func<SkinnedMeshRenderer, string, bool> isExplicitOverride,
            List<string> autoAdjustments, List<string> warnings) {
            if (root == null) return;
            var outfitArray = (outfits ?? Array.Empty<GameObject>()).Where(o => o != null).ToArray();
            if (outfitArray.Length == 0) return;
            var bodyShapes = CollectBodyShapes(root, outfitArray);

            foreach (var outfit in outfitArray) {
                var bindings = ReadSyncBindings(root, outfit);
                var syncedByRenderer = new Dictionary<SkinnedMeshRenderer, HashSet<string>>();
                var boundLocalNames = new HashSet<string>(
                    bindings.Where(b => b != null && !string.IsNullOrWhiteSpace(b.localShape)).Select(b => b.localShape),
                    StringComparer.OrdinalIgnoreCase);
                void MarkSynced(SkinnedMeshRenderer smr, string shape) {
                    if (smr == null || string.IsNullOrWhiteSpace(shape)) return;
                    if (!syncedByRenderer.TryGetValue(smr, out var set)) {
                        set = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                        syncedByRenderer[smr] = set;
                    }
                    set.Add(shape);
                }

                foreach (var binding in bindings) {
                    if (binding.localRenderer == null || binding.localIndex < 0) continue;
                    MarkSynced(binding.localRenderer, binding.localShape);
                    if (!TryResolveReferenceWeight(root, binding, out var referenceWeight)) {
                        warnings?.Add($"BlendShapeSync reference missing: {binding.localRenderer.name}.{binding.localShape} <= {binding.referenceShape}");
                        continue;
                    }
                    var expected = binding.MapWeight(referenceWeight);
                    var explicitLocal = isExplicitOverride != null && isExplicitOverride(binding.localRenderer, binding.localShape);
                    if (!explicitLocal) {
                        var current = binding.localRenderer.GetBlendShapeWeight(binding.localIndex);
                        if (Mathf.Abs(current - expected) > 0.01f) {
                            binding.localRenderer.SetBlendShapeWeight(binding.localIndex, expected);
                            EditorUtility.SetDirty(binding.localRenderer);
                            autoAdjustments?.Add($"blendshape_ma_sync: {binding.localRenderer.name}.{binding.localShape}={expected:0.#} (ref {binding.referenceShape})");
                        }
                    }
                }

                foreach (var smr in outfit.GetComponentsInChildren<SkinnedMeshRenderer>(true)) {
                    if (smr == null || smr.sharedMesh == null) continue;
                    var mesh = smr.sharedMesh;
                    var dirty = false;
                    syncedByRenderer.TryGetValue(smr, out var synced);
                    for (var bi = 0; bi < mesh.blendShapeCount; bi++) {
                        var nm = mesh.GetBlendShapeName(bi) ?? "";
                        if (string.IsNullOrWhiteSpace(nm) || !IsSizeShape(nm)) continue;
                        if (synced != null && synced.Contains(nm)) continue;
                        if (boundLocalNames.Contains(nm)) continue;
                        if (isExplicitOverride != null && isExplicitOverride(smr, nm)) continue;
                        var cur = smr.GetBlendShapeWeight(bi);
                        if (FindBodyWeightForOutfitShape(nm, bodyShapes, bindings, out var bodyWeight, out var matchedBodyShape)) {
                            if (Mathf.Abs(cur - bodyWeight) > 0.5f) {
                                smr.SetBlendShapeWeight(bi, bodyWeight);
                                dirty = true;
                                autoAdjustments?.Add($"blendshape_match: {smr.name}.{nm}={bodyWeight:0.#} (body {matchedBodyShape})");
                            }
                        } else if (cur > 0.5f) {
                            smr.SetBlendShapeWeight(bi, 0f);
                            dirty = true;
                            autoAdjustments?.Add($"blendshape_outfit_reset_zero: {smr.name}.{nm}=0");
                        }
                    }
                    if (dirty) EditorUtility.SetDirty(smr);
                }
            }
        }

        static bool ShapesCrossMatch(string bodyShape, string outfitShape, bool outfitBound) {
            if (string.Equals(bodyShape, outfitShape, StringComparison.OrdinalIgnoreCase)) return true;
            var bc = CanonicalBlendShapeKey(bodyShape);
            var oc = CanonicalBlendShapeKey(outfitShape);
            if (bc.Length > 0 && string.Equals(bc, oc, StringComparison.Ordinal)) return true;
            if (outfitBound) return false;
            var bm = BraMode(bodyShape);
            var om = BraMode(outfitShape);
            if (bm.Length > 0 && om.Length > 0 && !string.Equals(bm, om, StringComparison.Ordinal)) return false;
            if (om.Length > 0) return false;
            return string.Equals(NormalizeBlendShapeKey(bodyShape), NormalizeBlendShapeKey(outfitShape), StringComparison.Ordinal);
        }

        public static List<ConsistencyIssue> EvaluateConsistency(
            GameObject root, IEnumerable<GameObject> outfits, Func<SkinnedMeshRenderer, string, bool> isExplicitOverride) {
            var issues = new List<ConsistencyIssue>();
            if (root == null) return issues;
            var outfitArray = (outfits ?? Array.Empty<GameObject>()).Where(o => o != null).ToArray();
            if (outfitArray.Length == 0) return issues;

            var allBindings = new List<SyncBinding>();
            foreach (var outfit in outfitArray) {
                allBindings.AddRange(ReadSyncBindings(root, outfit).Where(b => b.localRenderer != null && b.localIndex >= 0));
            }
            var shapeChangerNames = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var outfit in outfitArray) {
                foreach (var nm in CollectShapeChangerShapeNames(outfit)) shapeChangerNames.Add(nm);
            }
            var hasShrinkShapeChanger = shapeChangerNames.Any(nm => nm.StartsWith("Shrink_", StringComparison.OrdinalIgnoreCase));
            var outfitShapes = CollectOutfitShapes(outfitArray);
            var bodyShapes = CollectBodyShapes(root, outfitArray);

            // 1. MA BlendshapeSync bindings: the local outfit shape must match the
            // reference body shape value after remapping (MA applies this at build).
            foreach (var binding in allBindings) {
                if (!TryResolveReferenceWeight(root, binding, out var referenceWeight)) continue;
                var expected = binding.MapWeight(referenceWeight);
                var actual = binding.localRenderer.GetBlendShapeWeight(binding.localIndex);
                if (Mathf.Abs(actual - expected) > ActiveTolerance) {
                    var refName = binding.referenceRenderer != null ? binding.referenceRenderer.name : "avatar";
                    issues.Add(new ConsistencyIssue {
                        code = "blendshape_sync_mismatch",
                        severity = "critical",
                        summary = $"BlendShape同期値が一致しません: {binding.localRenderer.name}.{binding.localShape}={actual:0.#} / 参照 {refName}.{binding.referenceShape}={referenceWeight:0.#}",
                        metric = $"local={binding.localShape}:{actual:F1};ref={binding.referenceShape}:{referenceWeight:F1};expected={expected:F1}",
                    });
                }
            }

            var boundLocalKeys = new HashSet<string>(StringComparer.Ordinal);
            foreach (var b in allBindings) {
                boundLocalKeys.Add(b.localRenderer.GetInstanceID() + ":" + b.localShape);
            }

            var anyOutfitSizeHandling =
                allBindings.Any(b => IsSizeShape(b.localShape) || IsSizeShape(b.referenceShape)) ||
                outfitShapes.Any(s => IsSizeShape(s.name));
            if (anyOutfitSizeHandling) {
                // 2. Active size-fit shapes on the avatar body must be followed by
                // the outfit (same mode/key or an explicit MA binding), otherwise
                // the garment cannot match the body size.
                foreach (var body in bodyShapes) {
                    if (!body.active || body.weight <= ActiveTolerance) continue;
                    if (!IsSizeShape(body.name)) continue;
                    if (IsProtectedNonBodyBlendshape(body.name)) continue;
                    if (body.name.StartsWith("Shrink_", StringComparison.OrdinalIgnoreCase)) continue;
                    if (hasShrinkShapeChanger && string.Equals(body.name, "Thigh_small", StringComparison.OrdinalIgnoreCase)) continue;
                    if (shapeChangerNames.Contains(body.name)) continue;
                    if (isExplicitOverride != null && isExplicitOverride(body.smr, body.name)) {
                        // Explicit body overrides are still validated against outfit support.
                    }

                    var supported = false;
                    foreach (var binding in allBindings) {
                        if (ShapesCrossMatch(body.name, binding.referenceShape, false)) {
                            supported = true;
                            break;
                        }
                    }
                    var matchedUnbound = new List<OutfitShape>();
                    foreach (var shape in outfitShapes) {
                        var key = shape.smr.GetInstanceID() + ":" + shape.name;
                        if (boundLocalKeys.Contains(key)) continue;
                        if (!ShapesCrossMatch(body.name, shape.name, false)) continue;
                        supported = true;
                        matchedUnbound.Add(shape);
                    }
                    if (!supported) {
                        var otherMode = allBindings
                            .Select(b => b.referenceShape)
                            .Concat(outfitShapes.Select(s => s.name))
                            .FirstOrDefault(n => string.Equals(NormalizeBlendShapeKey(n), NormalizeBlendShapeKey(body.name), StringComparison.Ordinal) &&
                                                 !string.Equals(CanonicalBlendShapeKey(n), CanonicalBlendShapeKey(body.name), StringComparison.Ordinal));
                        var hint = string.IsNullOrEmpty(otherMode) ? "" : $" (衣装は別モード '{otherMode}' を参照)";
                        issues.Add(new ConsistencyIssue {
                            code = "blendshape_size_unmatched",
                            severity = "critical",
                            summary = $"素体のサイズシェイプキー '{body.name}'={body.weight:0.#} に追従する衣装シェイプキーがありません{hint}",
                            metric = $"body={body.name}:{body.weight:F1};outfits={outfitArray.Length}",
                        });
                    } else {
                        foreach (var shape in matchedUnbound.Where(s => s.active)) {
                            if (Mathf.Abs(shape.weight - body.weight) <= ActiveTolerance) continue;
                            issues.Add(new ConsistencyIssue {
                                code = "blendshape_size_mismatch",
                                severity = "critical",
                                summary = $"衣装シェイプキーのサイズが素体と一致しません: 素体 '{body.name}'={body.weight:0.#} / 衣装 '{shape.smr.name}.{shape.name}'={shape.weight:0.#}",
                                metric = $"body={body.name}:{body.weight:F1};outfit={shape.name}:{shape.weight:F1}",
                            });
                        }
                    }
                }

                // 3. Active size-fit shapes on outfits that are not bound by MA sync
                // must match the corresponding body value (default 0 when unmatched).
                foreach (var shape in outfitShapes) {
                    if (!shape.active || shape.weight <= ActiveTolerance) continue;
                    if (!IsSizeShape(shape.name)) continue;
                    if (shapeChangerNames.Contains(shape.name)) continue;
                    if (isExplicitOverride != null && isExplicitOverride(shape.smr, shape.name)) continue;
                    if (boundLocalKeys.Contains(shape.smr.GetInstanceID() + ":" + shape.name)) continue;
                    if (!FindBodyWeightForOutfitShape(shape.name, bodyShapes, allBindings, out var bodyWeight, out var bodyName)) continue;
                    if (Mathf.Abs(shape.weight - bodyWeight) <= ActiveTolerance) continue;
                    // Avoid duplicate report when step 2 already emitted mismatch for the same pair.
                    if (bodyShapes.Any(b => b.active && b.weight > ActiveTolerance && IsSizeShape(b.name) &&
                        ShapesCrossMatch(b.name, shape.name, false) && Mathf.Abs(shape.weight - b.weight) > ActiveTolerance)) continue;
                    issues.Add(new ConsistencyIssue {
                        code = "blendshape_size_mismatch",
                        severity = "critical",
                        summary = $"衣装シェイプキーのサイズが素体と一致しません: 衣装 '{shape.smr.name}.{shape.name}'={shape.weight:0.#} / 素体 '{bodyName}'={bodyWeight:0.#}",
                        metric = $"outfit={shape.name}:{shape.weight:F1};body={bodyName}:{bodyWeight:F1}",
                    });
                }
            }
            return issues;
        }
    }
}
