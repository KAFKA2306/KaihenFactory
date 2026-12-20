using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.RegularExpressions;

namespace KaihenFactory {
    // Item 212: dependency-free expression preset planning and face close-up
    // composition shared by Batch.cs and standalone tests. Unity Editor code
    // cannot run in CI, so the fail-closed preset filtering, display-name
    // resolution, face framing math, and 4-angle preview path classification
    // live here and are verified by compiling this file with dotnet.
    public enum ExpressionBindingKind {
        BlendShape,
        Toggle,
        Unsupported,
    }

    [Serializable]
    public sealed class ExpressionBinding {
        public string kind = "";
        public string path = "";
        public string name = "";
        public float value;
        public bool enabled;
    }

    [Serializable]
    public sealed class ExpressionShapeTarget {
        public string renderer_path = "";
        public string shape_name = "";
    }

    [Serializable]
    public sealed class ExpressionPresetCandidate {
        public string id = "";
        public string display_name = "";
        public bool change_default_face;
        public List<ExpressionBinding> bindings = new List<ExpressionBinding>();
        public string source_error = "";
    }

    [Serializable]
    public sealed class ExpressionPresetPlan {
        public const int MaxPresets = 4;
        public List<ExpressionPresetCandidate> presets = new List<ExpressionPresetCandidate>();
        public List<string> skipped_reasons = new List<string>();
        public string status = "unavailable";
        public string reason = "";
    }

    public sealed class ExpressionAvailability {
        public List<ExpressionShapeTarget> blendshapes = new List<ExpressionShapeTarget>();
        public List<string> objects = new List<string>();

        public void AddBlendShape(string rendererPath, string shapeName) {
            var path = KaihenExpressionPreset.NormalizePath(rendererPath);
            var name = (shapeName ?? "").Trim();
            if (string.IsNullOrEmpty(name)) return;
            if (blendshapes.Any(b => string.Equals(b.renderer_path, path, StringComparison.Ordinal) &&
                                     string.Equals(b.shape_name, name, StringComparison.Ordinal))) return;
            blendshapes.Add(new ExpressionShapeTarget { renderer_path = path, shape_name = name });
        }

        public void AddObject(string path) {
            var normalized = KaihenExpressionPreset.NormalizePath(path);
            if (string.IsNullOrEmpty(normalized)) return;
            if (!objects.Contains(normalized)) objects.Add(normalized);
        }

        public bool HasBlendShape(string rendererPath, string shapeName) {
            var path = KaihenExpressionPreset.NormalizePath(rendererPath);
            var name = (shapeName ?? "").Trim();
            return blendshapes.Any(b => string.Equals(b.renderer_path, path, StringComparison.Ordinal) &&
                                        string.Equals(b.shape_name, name, StringComparison.Ordinal));
        }

        public bool HasObject(string path) {
            var normalized = KaihenExpressionPreset.NormalizePath(path);
            return !string.IsNullOrEmpty(normalized) &&
                   objects.Any(o => string.Equals(o, normalized, StringComparison.Ordinal));
        }
    }

    [Serializable]
    public sealed class FaceCloseUpView {
        public float center_x, center_y, center_z;
        public float size_x, size_y, size_z;
        public float view_dir_x, view_dir_y, view_dir_z;
        public float camera_distance;
        public float fov_degrees;
    }

    public static class KaihenExpressionPreset {
        public const string PreviewRoot = ".kaihenfactory/previews";
        public const float DefaultFovDegrees = 30f;
        public const float DefaultDistanceScale = 1.10f;
        static readonly Regex UuidPattern = new Regex(
            "[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}",
            RegexOptions.Compiled);
        static readonly string[] FourAngleNames = { "front", "diagonal", "back", "feet" };

        public static string NormalizePath(string raw) {
            if (string.IsNullOrWhiteSpace(raw)) return "";
            return raw.Trim().Replace('\\', '/').Trim('/');
        }

        public static bool IsSafeRelativePath(string raw) {
            if (string.IsNullOrWhiteSpace(raw)) return true;
            var normalized = raw.Trim().Replace('\\', '/');
            if (normalized.StartsWith("/", StringComparison.Ordinal)) return false;
            foreach (var part in normalized.Split('/')) {
                if (part.Length == 0 || part == "." || part == "..") return false;
            }
            return true;
        }

        public static string SanitizeDisplayName(string raw) {
            if (string.IsNullOrWhiteSpace(raw)) return "";
            var cleaned = UuidPattern.Replace(raw, "（ID省略）");
            return cleaned.Trim();
        }

        // Mirrors Face Emo 1.7.0 ModeNameProvider: only the default-face mode
        // using animation-name display uses the AnimationClip name; all other
        // modes expose their explicit DisplayName.
        public static string ResolveDisplayName(
            string displayName, string clipName, bool useAnimationNameAsDisplayName, bool changeDefaultFace) {
            if (changeDefaultFace && useAnimationNameAsDisplayName && !string.IsNullOrWhiteSpace(clipName))
                return clipName.Trim();
            return (displayName ?? "").Trim();
        }

        // Converts one sampled animation curve into the only override formats
        // KaihenFactory persists/restores (BlendShape and Toggle). Anything else
        // is rejected so a partial or guessed pose is never presented as a preset.
        public static bool TryCreateBindingFromCurve(
            string bindingType, string propertyName, string path,
            int keyCount, float firstKeyValue, float lastKeyValue,
            out ExpressionBinding binding, out string error) {
            binding = null;
            error = "";
            var type = (bindingType ?? "").Trim();
            var prop = (propertyName ?? "").Trim();
            if (keyCount <= 0) {
                error = "アニメーションキーがありません";
                return false;
            }
            if (!IsSafeRelativePath(path)) {
                error = "対象パスが不正です";
                return false;
            }
            var normalizedPath = NormalizePath(path);
            var isSkinned = type == "SkinnedMeshRenderer" || type.EndsWith(".SkinnedMeshRenderer", StringComparison.Ordinal);
            if (isSkinned && prop.StartsWith("blendShape.", StringComparison.Ordinal)) {
                var shape = prop.Substring("blendShape.".Length).Trim();
                if (string.IsNullOrEmpty(shape)) {
                    error = "BlendShape名が空です";
                    return false;
                }
                if (float.IsNaN(lastKeyValue) || float.IsInfinity(lastKeyValue) || lastKeyValue < 0f || lastKeyValue > 100f) {
                    error = "BlendShape値が 0〜100 の範囲外です: " + shape;
                    return false;
                }
                binding = new ExpressionBinding {
                    kind = "blendshape",
                    path = normalizedPath,
                    name = shape,
                    value = lastKeyValue,
                    enabled = true,
                };
                return true;
            }
            var isGameObject = type == "GameObject" || type.EndsWith(".GameObject", StringComparison.Ordinal);
            if (isGameObject && prop == "m_IsActive") {
                if (string.IsNullOrEmpty(normalizedPath)) {
                    error = "Toggle対象パスが空です";
                    return false;
                }
                if (float.IsNaN(firstKeyValue) || float.IsInfinity(firstKeyValue)) {
                    error = "Toggle値が不正です";
                    return false;
                }
                binding = new ExpressionBinding {
                    kind = "toggle",
                    path = normalizedPath,
                    name = "",
                    value = 0f,
                    enabled = firstKeyValue > 0.5f,
                };
                return true;
            }
            error = "未対応のアニメーションカーブです: " + (type.Length == 0 ? "不明" : type) + "." + prop;
            return false;
        }

        static ExpressionBinding NormalizeBinding(ExpressionBinding binding) {
            var kind = (binding.kind ?? "").Trim().ToLowerInvariant();
            return new ExpressionBinding {
                kind = kind,
                path = NormalizePath(binding.path),
                name = (binding.name ?? "").Trim(),
                value = binding.value,
                enabled = binding.enabled,
            };
        }

        static string DisplayTargetPath(string path) {
            return string.IsNullOrEmpty(path) ? "(ルート)" : path;
        }

        static List<ExpressionBinding> MergeBindings(List<ExpressionBinding> bindings) {
            var merged = new List<ExpressionBinding>();
            var indexByKey = new Dictionary<string, int>(StringComparer.Ordinal);
            foreach (var binding in bindings) {
                var key = binding.kind + "\u001f" + binding.path + "\u001f" + binding.name;
                if (indexByKey.TryGetValue(key, out var existing)) {
                    merged[existing] = binding;
                } else {
                    indexByKey[key] = merged.Count;
                    merged.Add(binding);
                }
            }
            return merged;
        }

        static string JoinReasons(IEnumerable<string> reasons, int max) {
            var list = reasons.Where(r => !string.IsNullOrWhiteSpace(r)).Take(max).ToArray();
            return string.Join(" / ", list);
        }

        public static ExpressionPresetPlan Unavailable(string reason) {
            return new ExpressionPresetPlan {
                status = "unavailable",
                reason = string.IsNullOrWhiteSpace(reason) ? "表情プリセットを利用できません" : reason,
            };
        }

        // Filters Face Emo candidates to real, safely switchable avatar presets.
        // Every skipped or missing candidate is recorded with its reason, and at
        // most four presets are planned so the gallery stays focused.
        public static ExpressionPresetPlan BuildPlan(
            IEnumerable<ExpressionPresetCandidate> candidates, ExpressionAvailability availability) {
            var plan = new ExpressionPresetPlan();
            var inventory = availability ?? new ExpressionAvailability();
            var seenNames = new HashSet<string>(StringComparer.Ordinal);
            var source = (candidates ?? Enumerable.Empty<ExpressionPresetCandidate>())
                .Where(c => c != null)
                .ToList();
            foreach (var candidate in source) {
                var id = (candidate.id ?? "").Trim();
                var rawName = candidate.display_name ?? "";
                var name = SanitizeDisplayName(rawName);
                if (string.IsNullOrEmpty(id)) {
                    plan.skipped_reasons.Add("表情IDが未設定のプリセットをスキップしました");
                    continue;
                }
                if (string.IsNullOrEmpty(name)) {
                    plan.skipped_reasons.Add("表情名が未設定のプリセットをスキップしました: " + id);
                    continue;
                }
                if (!string.IsNullOrWhiteSpace(candidate.source_error)) {
                    plan.skipped_reasons.Add("表情「" + name + "」をスキップ: " + candidate.source_error.Trim());
                    continue;
                }
                var rawBindings = candidate.bindings ?? new List<ExpressionBinding>();
                if (rawBindings.Count == 0) {
                    if (candidate.change_default_face)
                        plan.skipped_reasons.Add("既定顔モード「" + name + "」は表情プリセットに含めません");
                    else
                        plan.skipped_reasons.Add("表情「" + name + "」に利用できるアニメーションがありません");
                    continue;
                }
                var normalized = new List<ExpressionBinding>();
                string validationError = "";
                foreach (var raw in rawBindings) {
                    if (raw == null) {
                        validationError = "空の切り替え設定があります";
                        break;
                    }
                    if (!IsSafeRelativePath(raw.path)) {
                        validationError = "対象パスが不正です: " + (raw.path ?? "");
                        break;
                    }
                    var binding = NormalizeBinding(raw);
                    if (binding.kind == "blendshape") {
                        if (string.IsNullOrEmpty(binding.name)) {
                            validationError = "BlendShape名が空です";
                            break;
                        }
                        if (float.IsNaN(binding.value) || float.IsInfinity(binding.value) ||
                            binding.value < 0f || binding.value > 100f) {
                            validationError = "BlendShape値が 0〜100 の範囲外です: " + binding.name;
                            break;
                        }
                        if (!inventory.HasBlendShape(binding.path, binding.name)) {
                            validationError = "BlendShapeが見つかりません: " + binding.name +
                                " (" + DisplayTargetPath(binding.path) + ")";
                            break;
                        }
                    } else if (binding.kind == "toggle") {
                        if (string.IsNullOrEmpty(binding.path)) {
                            validationError = "Toggle対象パスが空です";
                            break;
                        }
                        if (!inventory.HasObject(binding.path)) {
                            validationError = "切替対象が見つかりません: " + binding.path;
                            break;
                        }
                    } else {
                        validationError = "未対応の切り替え種別です: " + (binding.kind ?? "");
                        break;
                    }
                    normalized.Add(binding);
                }
                if (!string.IsNullOrEmpty(validationError)) {
                    plan.skipped_reasons.Add("表情「" + name + "」をスキップ: " + validationError);
                    continue;
                }
                if (!seenNames.Add(name)) {
                    plan.skipped_reasons.Add("表情「" + name + "」は同名のためスキップしました");
                    continue;
                }
                if (plan.presets.Count >= ExpressionPresetPlan.MaxPresets) {
                    plan.skipped_reasons.Add("表情「" + name + "」は最大" + ExpressionPresetPlan.MaxPresets + "件を超えるためスキップしました");
                    continue;
                }
                plan.presets.Add(new ExpressionPresetCandidate {
                    id = id,
                    display_name = name,
                    change_default_face = candidate.change_default_face,
                    bindings = MergeBindings(normalized),
                    source_error = "",
                });
            }
            if (plan.presets.Count > 0) {
                plan.status = "planned";
                plan.reason = "";
            } else {
                plan.status = "unavailable";
                plan.reason = plan.skipped_reasons.Count == 0
                    ? "Face Emoに登録された表情プリセットがありません"
                    : "利用できる表情プリセットがありません: " + JoinReasons(plan.skipped_reasons, 3);
            }
            return plan;
        }

        static float Clamp(float value, float min, float max) {
            if (value < min) return min;
            if (value > max) return max;
            return value;
        }

        static bool IsFinite(float value) => !float.IsNaN(value) && !float.IsInfinity(value);

        static float ComputeCameraDistance(
            float extentsX, float extentsY, float extentsZ,
            float viewDirX, float viewDirY, float viewDirZ,
            float fovDegrees, float aspect, float distanceScale) {
            var vLen = (float)Math.Sqrt(viewDirX * viewDirX + viewDirY * viewDirY + viewDirZ * viewDirZ);
            var vx = vLen > 1e-5f ? viewDirX / vLen : 0f;
            var vy = vLen > 1e-5f ? viewDirY / vLen : 0f;
            var vz = vLen > 1e-5f ? viewDirZ / vLen : 1f;
            var rx = vz;
            var rz = -vx;
            var rLen = (float)Math.Sqrt(rx * rx + rz * rz);
            if (rLen < 1e-5f) {
                rx = 1f;
                rz = 0f;
            } else {
                rx /= rLen;
                rz /= rLen;
            }
            var ux = vy * rz - vz * 0f;
            var uy = vz * rx - vx * rz;
            var uz = vx * 0f - vy * rx;
            var ex = Math.Abs(extentsX);
            var ey = Math.Abs(extentsY);
            var ez = Math.Abs(extentsZ);
            var halfW = Math.Abs(rx) * ex + Math.Abs(rz) * ez;
            var halfH = Math.Abs(ux) * ex + Math.Abs(uy) * ey + Math.Abs(uz) * ez;
            var halfD = Math.Abs(vx) * ex + Math.Abs(vy) * ey + Math.Abs(vz) * ez;
            var safeAspect = aspect > 0.5f ? aspect : 0.5f;
            var reqHalf = Math.Max(Math.Max(halfH, 0.05f), halfW / safeAspect);
            var tanHalfFov = (float)Math.Tan(fovDegrees * 0.5f * Math.PI / 180.0);
            if (tanHalfFov < 0.05f) tanHalfFov = 0.05f;
            return (reqHalf / tanHalfFov) * distanceScale + halfD;
        }

        // Computes the identical close-up framing box around the avatar's face
        // from the visible avatar bounds and the humanoid Head bone position.
        // All expression captures reuse this one view so framing and lighting
        // never drift between neutral and expression images.
        public static bool TryComputeFaceCloseUp(
            float avatarMinX, float avatarMinY, float avatarMinZ,
            float avatarMaxX, float avatarMaxY, float avatarMaxZ,
            float headX, float headY, float headZ,
            out FaceCloseUpView view, out string error,
            float fovDegrees = DefaultFovDegrees, float distanceScale = DefaultDistanceScale) {
            view = null;
            error = "";
            if (!IsFinite(avatarMinX) || !IsFinite(avatarMinY) || !IsFinite(avatarMinZ) ||
                !IsFinite(avatarMaxX) || !IsFinite(avatarMaxY) || !IsFinite(avatarMaxZ) ||
                !IsFinite(headX) || !IsFinite(headY) || !IsFinite(headZ)) {
                error = "顔アップの座標が有限値ではありません";
                return false;
            }
            var width = avatarMaxX - avatarMinX;
            var height = avatarMaxY - avatarMinY;
            var depth = avatarMaxZ - avatarMinZ;
            if (width <= 0.01f || depth <= 0.01f || height < 0.20f || height > 4.0f) {
                error = "アバターのバウンディングサイズが顔アップ計算に適していません";
                return false;
            }
            if (!IsFinite(fovDegrees) || fovDegrees <= 1f || fovDegrees >= 170f ||
                !IsFinite(distanceScale) || distanceScale <= 0.2f || distanceScale > 5f) {
                error = "顔アップのカメラ設定が不正です";
                return false;
            }
            if (headY < avatarMinY - height * 0.10f || headY > avatarMaxY + height * 0.15f ||
                headX < avatarMinX - width || headX > avatarMaxX + width ||
                headZ < avatarMinZ - depth || headZ > avatarMaxZ + depth) {
                error = "顔ボーン（Head）の位置がアバター範囲外です";
                return false;
            }
            var headHeight = Clamp(height * 0.155f, 0.12f, 0.36f);
            var faceHeight = headHeight * 0.92f;
            var faceWidth = faceHeight * 0.82f;
            var faceDepth = faceHeight * 0.80f;
            var centerY = headY + headHeight * 0.32f;
            centerY = Clamp(centerY, avatarMinY + faceHeight * 0.5f, avatarMaxY - faceHeight * 0.5f);
            var vx = 0.0f;
            var vy = 0.04f;
            var vz = 1.0f;
            var vLen = (float)Math.Sqrt(vx * vx + vy * vy + vz * vz);
            vx /= vLen;
            vy /= vLen;
            vz /= vLen;
            view = new FaceCloseUpView {
                center_x = headX,
                center_y = centerY,
                center_z = headZ,
                size_x = faceWidth,
                size_y = faceHeight,
                size_z = faceDepth,
                view_dir_x = vx,
                view_dir_y = vy,
                view_dir_z = vz,
                fov_degrees = fovDegrees,
                camera_distance = ComputeCameraDistance(
                    faceWidth * 0.5f, faceHeight * 0.5f, faceDepth * 0.5f,
                    vx, vy, vz, fovDegrees, 1.0f, distanceScale),
            };
            return true;
        }

        public static string FacePreviewRelativePath(string selectionId) {
            return PreviewRoot + "/" + (selectionId ?? "").Trim() + "/face.png";
        }

        public static string ExpressionPreviewRelativePath(string selectionId, int oneBasedIndex) {
            return PreviewRoot + "/" + (selectionId ?? "").Trim() + "/expression_" + oneBasedIndex + ".png";
        }

        public static bool IsFourAnglePreviewPath(string selectionId, string relativePath) {
            var id = (selectionId ?? "").Trim();
            if (string.IsNullOrEmpty(id)) return false;
            var normalized = NormalizePath(relativePath);
            foreach (var angle in FourAngleNames) {
                if (normalized == PreviewRoot + "/" + id + "/" + angle + ".png") return true;
            }
            return false;
        }

        public static bool IsExpressionPreviewPath(string selectionId, string relativePath) {
            var id = (selectionId ?? "").Trim();
            if (string.IsNullOrEmpty(id)) return false;
            var normalized = NormalizePath(relativePath);
            var prefix = PreviewRoot + "/" + id + "/";
            if (!normalized.StartsWith(prefix, StringComparison.Ordinal)) return false;
            var file = normalized.Substring(prefix.Length);
            if (file == "face.png") return true;
            return Regex.IsMatch(file, "^expression_[0-9]+\\.png$", RegexOptions.CultureInvariant);
        }

        // Only the four canonical angle paths ever enter Visual QA metrics
        // (fgMin / clip). Face close-ups and expression captures are excluded.
        public static string[] SelectFourAnglePathsForQa(string selectionId, IEnumerable<string> paths) {
            var result = new List<string>();
            var seen = new HashSet<string>(StringComparer.Ordinal);
            foreach (var raw in paths ?? Enumerable.Empty<string>()) {
                var normalized = NormalizePath(raw);
                if (!IsFourAnglePreviewPath(selectionId, normalized)) continue;
                if (seen.Add(normalized)) result.Add(normalized);
            }
            return result.ToArray();
        }
    }
}
