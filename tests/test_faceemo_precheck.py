"""Regression tests for the Face Emo precheck integrated into KaihenFactory.

The compact pixel-free fixture below is derived from the Face Emo verification
kit (item 172) and contains only synthetic/trimmed Unity YAML needed to exercise
the shipped C# checker (`unity/Editor/KaihenFaceEmoPrecheck.cs`). Fixtures are
generated in temporary directories because repository policy excludes Assets/
and *.meta from Git.
"""
import base64
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
import uuid
import zlib
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
SRC_PKG = ROOT / "src" / "kaihenfactory"
if str(SRC_PKG) not in sys.path:
    sys.path.insert(0, str(SRC_PKG))

import kaihen  # noqa: E402

KIT_SHA256 = "A6313447E579359D2C7C146E7B350E1F735FF2E3D1B50E089EA681BF0DA230EA"

FIXTURE_B64 = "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"
BASE_FILES = json.loads(zlib.decompress(base64.b64decode(FIXTURE_B64)).decode("utf-8"))

VARIANT = "Assets/Test/GeneratedVariant.prefab"
PRE = "Assets/Suzuryg/FaceEmo/Prefabs/GeneratedVariantAvatar_e2a2de79e97f4ffe9261d6571e657a44/FaceEmoPrefab.prefab"
EXMENU = "Assets/Suzuryg/FaceEmo/Generated/20261219_173747/FaceEmo_ExMenu.asset"
FX = "Assets/Suzuryg/FaceEmo/Generated/20261219_173747/FaceEmo_FX.controller"
PROJECT = "Assets/KaihenFactory/FaceEmo/22222222-2222-2222-2222-222222222222/FaceEmoProject.asset"

SETUP_PREFAB = "Assets/Test/ExistingFaceEmoSetup.prefab"
SETUP_GUID = "529d46a520d878747ab0fd0abef74b69"
COPIED_PROJECT = "Assets/KaihenFactory/FaceEmo/22222222-2222-2222-2222-222222222222/FaceEmoProjectCopy.asset"
COPIED_GUID = "2633ce84a923db6468380f7f6d417d56"

EXPECT = ["--expect-expression", "friendly smile", "--expect-expression", "amused smirk", "--require-registered"]
INTEGRATION = ["--validate-target-avatar-path", "--distinguish-default-shell"]
CHILD_PREFAB = "Assets/Test/Item75Analog.prefab"
CHILD_ARGS = ["--avatar-prefab", CHILD_PREFAB]

SOURCE_FX_CONTROLLER = "Assets/Test/SourceFx.controller"
SOURCE_FX_CONTROLLER_GUID = "c0ffee00000000000000000000000010"
SOURCE_FX_ANIM = "Assets/Test/SourceFxMouthOpen.anim"
SOURCE_FX_ANIM_GUID = "c0ffee00000000000000000000000011"
SOURCE_FX_VISEME_ANIM = "Assets/Test/SourceFxViseme.anim"
SOURCE_FX_VISEME_ANIM_GUID = "c0ffee00000000000000000000000012"


def _source_fx_curve_item(shape: str, value: int) -> str:
    return f"""  - curve:
      serializedVersion: 2
      m_Curve:
      - serializedVersion: 3
        time: 0
        value: 0
        inSlope: 0
        outSlope: 0
        tangentMode: 136
        weightedMode: 0
        inWeight: 0.33333334
        outWeight: 0.33333334
      - serializedVersion: 3
        time: 0.1
        value: {value}
        inSlope: 0
        outSlope: 0
        tangentMode: 136
        weightedMode: 0
        inWeight: 0.33333334
        outWeight: 0.33333334
    attribute: blendShape.{shape}
    path: Body
    classID: 137
    script: {{fileID: 0}}
    flags: 0
"""


def _write_source_fx_anim(root: Path, rel: str, guid: str, curves: list[tuple[str, int]]) -> None:
    items = "".join(_source_fx_curve_item(shape, value) for shape, value in curves)
    text = (
        "%YAML 1.1\n"
        "%TAG !u! tag:unity3d.com,2011:\n"
        "--- !u!74 &7400000\n"
        "AnimationClip:\n"
        "  m_ObjectHideFlags: 0\n"
        f"  m_Name: {Path(rel).stem}\n"
        "  serializedVersion: 7\n"
        "  m_Legacy: 0\n"
        "  m_Compressed: 0\n"
        "  m_UseHighQualityCurve: 1\n"
        "  m_RotationCurves: []\n"
        "  m_CompressedRotationCurves: []\n"
        "  m_EulerCurves: []\n"
        "  m_PositionCurves: []\n"
        "  m_ScaleCurves: []\n"
        "  m_FloatCurves:\n" + items +
        "  m_PPtrCurves: []\n"
        "  m_EditorCurves: []\n"
        "  m_SampleRate: 60\n"
        "  m_WrapMode: 0\n"
    )
    path = root / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8", newline="\n")
    path.with_suffix(".anim.meta").write_text(
        "fileFormatVersion: 2\n"
        f"guid: {guid}\n"
        "NativeFormatImporter:\n"
        "  externalObjects: {}\n"
        "  mainObjectFileID: 7400000\n"
        "  userData: \n"
        "  assetBundleName: \n"
        "  assetBundleVariant: \n",
        encoding="utf-8",
        newline="\n",
    )


def _write_source_fx_controller(root: Path, anim_guid: str) -> None:
    text = (
        "%YAML 1.1\n"
        "%TAG !u! tag:unity3d.com,2011:\n"
        "--- !u!91 &9100000\n"
        "AnimatorController:\n"
        "  m_ObjectHideFlags: 0\n"
        "  m_Name: SourceFx\n"
        "  serializedVersion: 5\n"
        "  m_AnimatorParameters: []\n"
        "  m_AnimatorLayers:\n"
        "  - serializedVersion: 5\n"
        "    m_Name: Face\n"
        "    m_StateMachine: {fileID: 1107000000000000001}\n"
        "    m_Mask: {fileID: 0}\n"
        "    m_Motions: []\n"
        "    m_Behaviours: []\n"
        "    m_BlendingMode: 0\n"
        "    m_SyncedLayerIndex: -1\n"
        "    m_DefaultWeight: 0\n"
        "    m_IKPass: 0\n"
        "    m_SyncedLayerAffectsTiming: 0\n"
        "    m_Controller: {fileID: 9100000}\n"
        "--- !u!1107 &1107000000000000001\n"
        "AnimatorStateMachine:\n"
        "  serializedVersion: 6\n"
        "  m_ObjectHideFlags: 0\n"
        "  m_Name: Face\n"
        "  m_ChildStates: []\n"
        "  m_ChildStateMachines: []\n"
        "  m_AnyStateTransitions:\n"
        "  - {fileID: 1101000000000000002}\n"
        "  m_EntryTransitions: []\n"
        "  m_StateMachineTransitions: {}\n"
        "  m_StateMachineBehaviours: []\n"
        "  m_AnyStatePosition: {x: 50, y: 20, z: 0}\n"
        "  m_EntryPosition: {x: 50, y: 120, z: 0}\n"
        "  m_ExitPosition: {x: 800, y: 120, z: 0}\n"
        "  m_ParentStateMachinePosition: {x: 800, y: 20, z: 0}\n"
        "  m_DefaultState: {fileID: 0}\n"
        "--- !u!1101 &1101000000000000002\n"
        "AnimatorStateTransition:\n"
        "  m_ObjectHideFlags: 0\n"
        "  m_Name: \n"
        "  m_Conditions:\n"
        "  - m_ConditionMode: 6\n"
        "    m_ConditionEvent: GestureLeft\n"
        "    m_EventTreshold: 1\n"
        "  m_DstStateMachine: {fileID: 0}\n"
        "  m_DstState: {fileID: 1102000000000000001}\n"
        "  m_Solo: 0\n"
        "  m_Mute: 0\n"
        "  m_IsExit: 0\n"
        "  serializedVersion: 3\n"
        "  m_TransitionDuration: 0.1\n"
        "  m_TransitionOffset: 0\n"
        "  m_ExitTime: 0.75\n"
        "  m_HasExitTime: 0\n"
        "  m_HasFixedDuration: 1\n"
        "  m_InterruptionSource: 0\n"
        "  m_OrderedInterruption: 1\n"
        "  m_CanTransitionToSelf: 1\n"
        "--- !u!1102 &1102000000000000001\n"
        "AnimatorState:\n"
        "  serializedVersion: 6\n"
        "  m_ObjectHideFlags: 0\n"
        "  m_Name: MouthOpen\n"
        "  m_Speed: 1\n"
        "  m_CycleOffset: 0\n"
        "  m_Transitions: []\n"
        "  m_StateMachineBehaviours: []\n"
        "  m_Position: {x: 50, y: 50, z: 0}\n"
        "  m_IKOnFeet: 0\n"
        "  m_WriteDefaultValues: 1\n"
        "  m_Mirror: 0\n"
        "  m_SpeedParameterActive: 0\n"
        "  m_MirrorParameterActive: 0\n"
        "  m_CycleOffsetParameterActive: 0\n"
        "  m_TimeParameterActive: 0\n"
        f"  m_Motion: {{fileID: 7400000, guid: {anim_guid}, type: 2}}\n"
        "  m_Tag: \n"
        "  m_SpeedParameter: \n"
        "  m_MirrorParameter: \n"
        "  m_CycleOffsetParameter: \n"
        "  m_TimeParameter: \n"
    )
    path = root / SOURCE_FX_CONTROLLER
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8", newline="\n")
    path.with_suffix(".controller.meta").write_text(
        "fileFormatVersion: 2\n"
        f"guid: {SOURCE_FX_CONTROLLER_GUID}\n"
        "NativeFormatImporter:\n"
        "  externalObjects: {}\n"
        "  mainObjectFileID: 9100000\n"
        "  userData: \n"
        "  assetBundleName: \n"
        "  assetBundleVariant: \n",
        encoding="utf-8",
        newline="\n",
    )


def _attach_source_fx(root: Path, visemes: list[str] | None = None) -> None:
    layer = (
        "  baseAnimationLayers: []\n"
    )
    replacement = (
        "  baseAnimationLayers:\n"
        "  - type: 5\n"
        f"    animatorController: {{fileID: 9100000, guid: {SOURCE_FX_CONTROLLER_GUID}, type: 2}}\n"
    )
    _patch(root, "Assets/Test/AvatarSource.prefab", layer, replacement)
    if visemes:
        viseme_block = "  VisemeBlendShapes: []\n"
        new_block = "  VisemeBlendShapes:\n" + "".join(f"  - {name}\n" for name in visemes)
        _patch(root, "Assets/Test/AvatarSource.prefab", viseme_block, new_block)


def _add_source_fx_gesture(root: Path) -> None:
    _write_source_fx_anim(root, SOURCE_FX_ANIM, SOURCE_FX_ANIM_GUID,
                          [("mouth_o_3", 100), ("Smile", 80)])
    _write_source_fx_controller(root, SOURCE_FX_ANIM_GUID)
    _attach_source_fx(root)


def _add_source_fx_viseme_only(root: Path) -> None:
    _write_source_fx_anim(root, SOURCE_FX_VISEME_ANIM, SOURCE_FX_VISEME_ANIM_GUID,
                          [("vrc.v_aa", 100), ("Fcl_MTH_A", 90)])
    _write_source_fx_controller(root, SOURCE_FX_VISEME_ANIM_GUID)
    _attach_source_fx(root, visemes=["vrc.v_aa", "Fcl_MTH_A"])


CHILD_PREFAB_TEXT = """%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!1001 &1000000000000000001
PrefabInstance:
  m_ObjectHideFlags: 0
  serializedVersion: 2
  m_Modification:
    serializedVersion: 3
    m_TransformParent: {fileID: 0}
    m_Modifications: []
    m_RemovedComponents: []
    m_RemovedGameObjects: []
    m_AddedGameObjects: []
    m_AddedComponents: []
  m_SourcePrefab: {fileID: 100100000, guid: 6dbe4fda8ec03b24ba8ee2ecd3e8865c, type: 3}
"""


def _write_base(root: Path) -> Path:
    for rel, text in BASE_FILES.items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8", newline="\n")
    return root


def _patch(root: Path, rel: str, old: str, new: str) -> None:
    path = root / rel
    text = path.read_text(encoding="utf-8")
    if old not in text:
        raise AssertionError(f"fixture mutation target not found in {rel}: {old[:80]!r}")
    path.write_text(text.replace(old, new, 1), encoding="utf-8", newline="\n")


def _add_child_variant(root: Path) -> None:
    prefab = root / CHILD_PREFAB
    prefab.write_text(CHILD_PREFAB_TEXT, encoding="utf-8", newline="\n")
    prefab.with_suffix(".prefab.meta").write_text(
        "fileFormatVersion: 2\n"
        "guid: 75a00000000000000000000000000001\n"
        "PrefabImporter:\n  externalObjects: {}\n",
        encoding="utf-8",
        newline="\n",
    )


def _rewrite_menu_containers(root: Path, keep_registered: bool, keep_unregistered: bool) -> None:
    path = root / PROJECT
    text = path.read_text(encoding="utf-8")
    reg_id = re.search(r"  Registered: \{fileID: (-?\d+)\}", text).group(1)
    unreg_id = re.search(r"  Unregistered: \{fileID: (-?\d+)\}", text).group(1)

    def block(text_value: str, doc_id: str) -> tuple[int, int, str]:
        start = text_value.index(f"--- !u!114 &{doc_id}\n")
        nxt = text_value.find("\n--- !u!", start + 1)
        end = len(text_value) if nxt < 0 else nxt
        return start, end, text_value[start:end]

    def split_tail(value: str) -> tuple[str, str]:
        marker = "  m_EditorClassIdentifier:"
        pos = value.index(marker)
        pos = value.index("\n", pos) + 1
        return value[:pos], value[pos:]

    rs, re_, rblock = block(text, reg_id)
    us, ue, ublock = block(text, unreg_id)
    rhead, rtail = split_tail(rblock)
    uhead, _utail = split_tail(ublock)
    empty = "  Types: \n  Ids: []\n  Modes: []\n  Groups: []"
    new_reg = rhead + (rtail.rstrip("\n") if keep_registered else empty)
    new_unreg = uhead + (rtail.rstrip("\n") if keep_unregistered else empty)
    if rs < us:
        text = text[:rs] + new_reg + text[re_:us] + new_unreg + text[ue:]
    else:
        text = text[:us] + new_unreg + text[ue:rs] + new_reg + text[re_:]
    path.write_text(text, encoding="utf-8", newline="\n")


def _split_unity_docs(text: str):
    parts = re.split(r"(?m)^(?=--- !u!)", text)
    header = parts[0]
    docs = []
    for part in parts[1:]:
        match = re.match(r"--- !u!\d+ &(-?\d+)", part)
        if not match:
            raise AssertionError(f"malformed Unity YAML doc: {part[:60]!r}")
        docs.append((match.group(1), part))
    return header, docs


def _project_doc_ids(text: str) -> dict:
    _, docs = _split_unity_docs(text)
    result = {}
    for doc_id, body in docs:
        match = re.search(r"(?m)^  m_Name: (\S+)\s*$", body)
        if match:
            result[match.group(1)] = doc_id
    return result


def _make_variant_override_project(root: Path, synced: bool) -> None:
    """Model a saved Variant whose existing Face Emo components live in a base
    prefab and override their project references to a selection-owned copy."""
    project_text = (root / PROJECT).read_text(encoding="utf-8")
    ids = _project_doc_ids(project_text)
    copied_text = project_text.replace(
        "TargetAvatarPath: /GeneratedVariantAvatar",
        "TargetAvatarPath: /GeneratedVariant" if synced else "TargetAvatarPath: /GeneratedVariantAvatar",
        1,
    )
    copied = root / COPIED_PROJECT
    copied.parent.mkdir(parents=True, exist_ok=True)
    copied.write_text(copied_text, encoding="utf-8", newline="\n")
    copied.with_suffix(".asset.meta").write_text(
        "fileFormatVersion: 2\n"
        f"guid: {COPIED_GUID}\n"
        "NativeFormatImporter:\n  externalObjects: {}\n"
        "  mainObjectFileID: 11400000\n",
        encoding="utf-8",
        newline="\n",
    )

    variant_text = (root / VARIANT).read_text(encoding="utf-8")
    header, docs = _split_unity_docs(variant_text)
    setup_ids = {
        "3962346108373094334",
        "1801620227589440514",
        "7720750004200962269",
        "7764921418767368973",
        "2123457283542524612",
    }
    setup_docs = []
    kept_docs = []
    for doc_id, body in docs:
        if doc_id in setup_ids:
            if doc_id == "1801620227589440514":
                body = body.replace("  m_Father: {fileID: 1106369317215536619}", "  m_Father: {fileID: 0}")
            setup_docs.append(body)
        else:
            kept_docs.append(body)
    if len(setup_docs) != len(setup_ids):
        raise AssertionError("compact fixture FaceEmo docs changed; update override fixture")
    setup = root / SETUP_PREFAB
    setup.parent.mkdir(parents=True, exist_ok=True)
    setup.write_text(header + "".join(setup_docs), encoding="utf-8", newline="\n")
    setup.with_suffix(".prefab.meta").write_text(
        "fileFormatVersion: 2\n"
        f"guid: {SETUP_GUID}\n"
        "PrefabImporter:\n  externalObjects: {}\n",
        encoding="utf-8",
        newline="\n",
    )

    def override(component_id: str, field: str, asset_id: str) -> str:
        return (
            f"    - target: {{fileID: {component_id}, guid: {SETUP_GUID}, type: 3}}\n"
            f"      propertyPath: {field}\n"
            "      value: \n"
            f"      objectReference: {{fileID: {asset_id}, guid: {COPIED_GUID}, type: 2}}\n"
        )

    launcher_fields = [
        ("AV3Setting", "AV3Setting"),
        ("ThumbnailSetting", "ThumbnailSetting"),
        ("ExpressionEditorSetting", "ExpressionEditorSetting"),
        ("HierarchyViewState", "HierarchyViewState"),
        ("MenuItemListViewState", "MenuItemListViewState"),
        ("ViewSelection", "ViewSelection"),
        ("InspectorViewState", "InspectorViewState"),
    ]
    mods = "".join(
        override("2123457283542524612", field, ids[name])
        for field, name in launcher_fields
    )
    mods += override("7720750004200962269", "SerializableMenu", ids["SerializableMenu"])
    mods += override("7764921418767368973", "LatestBackup", ids["FaceEmoProject"])
    setup_instance = (
        "--- !u!1001 &515151515151515151\n"
        "PrefabInstance:\n"
        "  m_ObjectHideFlags: 0\n"
        "  serializedVersion: 2\n"
        "  m_Modification:\n"
        "    serializedVersion: 3\n"
        "    m_TransformParent: {fileID: 1106369317215536619}\n"
        "    m_Modifications:\n"
        + mods
        + "    m_RemovedComponents: []\n"
        "    m_RemovedGameObjects: []\n"
        "    m_AddedGameObjects: []\n"
        "    m_AddedComponents: []\n"
        f"  m_SourcePrefab: {{fileID: 100100000, guid: {SETUP_GUID}, type: 3}}\n"
    )
    (root / VARIANT).write_text(header + setup_instance + "".join(kept_docs), encoding="utf-8", newline="\n")


def mutate(root: Path, name: str) -> None:
    if name == "baseline":
        return
    if name == "duplicate_launcher":
        path = root / VARIANT
        text = path.read_text(encoding="utf-8")
        text += """--- !u!114 &999999999999999999
MonoBehaviour:
  m_ObjectHideFlags: 0
  m_CorrespondingSourceObject: {fileID: 0}
  m_PrefabInstance: {fileID: 0}
  m_PrefabAsset: {fileID: 0}
  m_GameObject: {fileID: 3962346108373094334}
  m_Enabled: 1
  m_EditorHideFlags: 0
  m_Script: {fileID: 11500000, guid: f95fa6f118f057d43b99a38d869062c6, type: 3}
  m_Name: 
  m_EditorClassIdentifier: 
"""
        path.write_text(text, encoding="utf-8", newline="\n")
    elif name == "missing_ma_parameters":
        _patch(root, PRE, "71a96d4ea0c344f39e277d82035bf9bd", "deadbeefdeadbeefdeadbeefdeadbeef")
    elif name == "mixed_write_defaults":
        path = root / FX
        text = path.read_text(encoding="utf-8")
        if text.count("m_WriteDefaultValues: 0") < 2:
            raise AssertionError("expected two uniform Write Defaults states")
        path.write_text(text.replace("m_WriteDefaultValues: 0", "m_WriteDefaultValues: 1", 1),
                        encoding="utf-8", newline="\n")
    elif name == "undefined_menu_parameter":
        _patch(root, EXMENU, "name: CN_EMOTE_PRELOCK_ENABLE", "name: NOT_DEFINED_PARAM")
    elif name == "missing_targetavatar":
        _patch(root, PROJECT, "TargetAvatarPath: /GeneratedVariantAvatar", "TargetAvatarPath: ")
        _patch(root, VARIANT, "TargetAvatar: {fileID: 715786696392870376}", "TargetAvatar: {fileID: 0}")
    elif name == "blendshape_sync_bad":
        path = root / VARIANT
        text = path.read_text(encoding="utf-8")
        text += """--- !u!114 &888888888888888888
MonoBehaviour:
  m_ObjectHideFlags: 0
  m_CorrespondingSourceObject: {fileID: 0}
  m_PrefabInstance: {fileID: 0}
  m_PrefabAsset: {fileID: 0}
  m_GameObject: {fileID: 3962346108373094334}
  m_Enabled: 1
  m_EditorHideFlags: 0
  m_Script: {fileID: 11500000, guid: cc11223344556677889900aabbccddee, type: 3}
  m_Name: 
  m_EditorClassIdentifier: 
  Bindings:
  - ReferenceMesh:
      referencePath: Body
    ReferenceBlendshape: (Wear bra)Breasts_Cow
    LocalBlendshape: (Wear bra)Breasts_Cow
"""
        path.write_text(text, encoding="utf-8", newline="\n")
    elif name == "variant_parent_resolves":
        _add_child_variant(root)
    elif name == "variant_grandparent_resolves":
        _patch(root, VARIANT, "TargetAvatar: {fileID: 715786696392870376}",
               "TargetAvatar: {fileID: 8836151658740542092}")
        _add_child_variant(root)
    elif name == "variant_parent_missing_fileid":
        _patch(root, VARIANT, "TargetAvatar: {fileID: 715786696392870376}",
               "TargetAvatar: {fileID: 999999999999999999}")
        _add_child_variant(root)
    elif name == "variant_parent_broken":
        _patch(root, VARIANT, "TargetAvatar: {fileID: 715786696392870376}",
               "TargetAvatar: {fileID: 8836151658740542092}")
        _patch(root, VARIANT,
               "m_SourcePrefab: {fileID: 100100000, guid: 8278f5998cdefb34b94b6d96d46ff366, type: 3}",
               "m_SourcePrefab: {fileID: 100100000, guid: deadbeefdeadbeefdeadbeefdeadbeef, type: 3}")
    elif name == "registered_empty_animation":
        path = root / PROJECT
        text = path.read_text(encoding="utf-8")
        text = text.replace("  Branches:\n  - {fileID: 2001}\n", "  Branches: []\n")
        text = text.replace("  Branches:\n  - {fileID: 2002}\n", "  Branches: []\n")
        path.write_text(text, encoding="utf-8", newline="\n")
    elif name == "registered_no_animation_non_default":
        _patch(root, PROJECT,
               "  DisplayName: friendly smile\n"
               "  UseAnimationNameAsDisplayName: 0\n"
               "  BlinkEnabled: 1\n"
               "  Animation: {fileID: 0}\n"
               "  Branches:\n"
               "  - {fileID: 2001}",
               "  DisplayName: friendly smile\n"
               "  UseAnimationNameAsDisplayName: 0\n"
               "  BlinkEnabled: 1\n"
               "  Animation: {fileID: 0}\n"
               "  Branches: []")
    elif name == "existing_default_face_neutral":
        _patch(root, PROJECT,
               "  ChangeDefaultFace: 0\n"
               "  DisplayName: friendly smile\n"
               "  UseAnimationNameAsDisplayName: 0\n"
               "  BlinkEnabled: 1\n"
               "  Animation: {fileID: 0}\n"
               "  Branches:\n"
               "  - {fileID: 2001}",
               "  ChangeDefaultFace: 1\n"
               "  DisplayName: Neutral\n"
               "  UseAnimationNameAsDisplayName: 0\n"
               "  BlinkEnabled: 1\n"
               "  Animation: {fileID: 0}\n"
               "  Branches: []")
        _patch(root, EXMENU, "  - name: friendly smile", "  - name: Neutral")
    elif name in ("variant_override_project", "variant_override_project_mismatch"):
        _make_variant_override_project(
            root,
            synced=name == "variant_override_project",
        )
    elif name == "unregistered_only":
        _rewrite_menu_containers(root, keep_registered=False, keep_unregistered=True)
    elif name == "default_shell":
        _rewrite_menu_containers(root, keep_registered=False, keep_unregistered=False)
    elif name == "targetavatar_path_synced":
        _patch(root, PROJECT, "TargetAvatarPath: /GeneratedVariantAvatar", "TargetAvatarPath: /GeneratedVariant")
    elif name == "targetavatar_root_uuid_synced":
        _patch(root, PROJECT, "TargetAvatarPath: /GeneratedVariantAvatar",
               "TargetAvatarPath: /22222222-2222-2222-2222-222222222222")
        _patch(root, VARIANT, "      value: GeneratedVariant",
               "      value: 22222222-2222-2222-2222-222222222222")
    elif name == "fx_undefined_condition_params":
        path = root / FX
        text = path.read_text(encoding="utf-8")
        text += """--- !u!1101 &1101999999999999991
AnimatorStateTransition:
  m_ObjectHideFlags: 0
  m_CorrespondingSourceObject: {fileID: 0}
  m_PrefabInstance: {fileID: 0}
  m_PrefabAsset: {fileID: 0}
  m_Name:
  m_Conditions:
  - m_ConditionMode: 1
    m_ConditionEvent: CN_EMOTE_SELECT_ONLY_LEFT
    m_EventTreshold: 0
  - m_ConditionMode: 2
    m_ConditionEvent: CN_EMOTE_SELECT_ONLY_RIGHT
    m_EventTreshold: 0
  - m_ConditionMode: 3
    m_ConditionEvent: CN_EMOTE_SELECT_PRIORITY_RIGHT
    m_EventTreshold: 0
"""
        path.write_text(text, encoding="utf-8", newline="\n")
    elif name == "fx_condition_params_defined":
        path = root / FX
        text = path.read_text(encoding="utf-8")
        added = "".join(
            "  - m_Name: " + param + "\n"
            "    m_Type: 4\n"
            "    m_DefaultFloat: 0\n"
            "    m_DefaultInt: 0\n"
            "    m_DefaultBool: 0\n"
            "    m_Controller: {fileID: 9100000}\n"
            for param in (
                "CN_EMOTE_SELECT_ONLY_LEFT",
                "CN_EMOTE_SELECT_ONLY_RIGHT",
                "CN_EMOTE_SELECT_PRIORITY_RIGHT",
            )
        )
        marker = "  m_AnimatorLayers:"
        if marker not in text:
            raise AssertionError("fixture FX controller is missing m_AnimatorLayers")
        path.write_text(text.replace(marker, added + marker, 1), encoding="utf-8", newline="\n")
        mutate(root, "fx_undefined_condition_params")
    elif name == "source_fx_gesture":
        _add_source_fx_gesture(root)
    elif name == "source_fx_viseme_only":
        _add_source_fx_viseme_only(root)
    elif name == "auto_generated_neutral_only":
        _patch(
            root,
            PROJECT,
            "  Types:\n"
            "  - 0\n"
            "  - 0\n"
            "  Ids:\n"
            "  - mode-1\n"
            "  - mode-2\n"
            "  Modes:\n"
            "  - {fileID: 1001}\n"
            "  - {fileID: 1002}",
            "  Types:\n"
            "  - 0\n"
            "  Ids:\n"
            "  - mode-1\n"
            "  Modes:\n"
            "  - {fileID: 1001}",
        )
        _patch(
            root,
            PROJECT,
            "  ChangeDefaultFace: 0\n"
            "  DisplayName: friendly smile\n"
            "  UseAnimationNameAsDisplayName: 0\n"
            "  BlinkEnabled: 1\n"
            "  Animation: {fileID: 0}\n"
            "  Branches:\n"
            "  - {fileID: 2001}",
            "  ChangeDefaultFace: 1\n"
            "  DisplayName: Neutral\n"
            "  UseAnimationNameAsDisplayName: 0\n"
            "  BlinkEnabled: 1\n"
            "  Animation: {fileID: 0}\n"
            "  Branches: []",
        )
        _patch(root, EXMENU, "  - name: friendly smile", "  - name: Neutral")
        mutate(root, "fx_condition_params_defined")
    else:
        raise AssertionError(f"unknown mutation {name}")


def write_result_json(root: Path, checks=None, sha=None, output_path=None, state="cau_registered") -> Path:
    payload = {
        "selection_id": "22222222-2222-2222-2222-222222222222",
        "state": state,
        "output_prefab_path": output_path or VARIANT,
        "output_sha256": sha if sha is not None else hashlib.sha256((root / VARIANT).read_bytes()).hexdigest(),
        "visual_qa_status": "passed",
        "visual_qa_checks": checks or [],
        "validation_errors": [],
    }
    path = root / "result.json"
    path.write_text(json.dumps(payload, ensure_ascii=False), encoding="utf-8", newline="\n")
    return path


PROGRAM_CS = r'''using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.Json;
using KaihenFactory;

static class Program {
    static int Main(string[] args) {
        if (args.Length > 0 && args[0] == "--api") {
            var options = new FaceEmoPrecheckOptions {
                ProjectRoot = args.Length > 1 ? args[1] : "",
                AvatarPrefab = args.Length > 2 ? args[2] : "",
                SelectionId = args.Length > 3 ? args[3] : "",
                ResultJson = args.Length > 4 ? args[4] : "",
            };
            for (int i = 5; i < args.Length; i++) options.ExpectExpressions.Add(args[i]);
            var result = KaihenFaceEmoPrecheck.Check(options);
            var payload = new Dictionary<string, object> {
                ["exit_code"] = result.ExitCode,
                ["error"] = result.Error,
                ["pass"] = result.PassCount,
                ["warn"] = result.WarnCount,
                ["fail"] = result.FailCount,
                ["findings"] = result.Findings.Select(f => new Dictionary<string, object> {
                    ["level"] = f.Level,
                    ["check"] = f.Check,
                    ["detail"] = f.Detail,
                    ["file"] = f.File,
                    ["field"] = f.Field,
                    ["guidance"] = KaihenFaceEmoPrecheck.JapaneseGuidance(f),
                }).ToList(),
            };
            Console.OutputEncoding = new UTF8Encoding(false);
            Console.WriteLine(JsonSerializer.Serialize(payload));
            return result.ExitCode;
        }
        return KaihenFaceEmoPrecheck.RunCli(args);
    }
}
'''


def build_harness(workdir: Path) -> Path:
    dotnet = shutil.which("dotnet")
    if not dotnet:
        raise unittest.SkipTest("dotnet SDK is required to compile KaihenFaceEmoPrecheck.cs")
    workdir.mkdir(parents=True, exist_ok=True)
    version = subprocess.run([dotnet, "--version"], capture_output=True, text=True, timeout=60)
    if version.returncode != 0:
        raise AssertionError("dotnet --version failed: " + version.stderr)
    major = int(version.stdout.strip().split(".")[0])
    tfm = f"net{major}.0"
    source = (ROOT / "unity" / "Editor" / "KaihenFaceEmoPrecheck.cs").as_posix()
    (workdir / "harness.csproj").write_text(
        f"""<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <TargetFramework>{tfm}</TargetFramework>
    <ImplicitUsings>disable</ImplicitUsings>
    <Nullable>disable</Nullable>
    <LangVersion>9.0</LangVersion>
    <AssemblyName>harness</AssemblyName>
  </PropertyGroup>
  <ItemGroup>
    <Compile Include="{source}" Link="KaihenFaceEmoPrecheck.cs" />
  </ItemGroup>
</Project>
""",
        encoding="utf-8",
    )
    (workdir / "Program.cs").write_text(PROGRAM_CS, encoding="utf-8")
    build = subprocess.run(
        [dotnet, "build", str(workdir / "harness.csproj"), "-c", "Release", "--nologo", "-v:q"],
        cwd=workdir,
        capture_output=True,
        text=True,
        timeout=240,
    )
    if build.returncode != 0:
        raise AssertionError("C# harness build failed:\n" + build.stdout + "\n" + build.stderr)
    matches = sorted((workdir / "bin").rglob("harness.exe"))
    if not matches:
        raise AssertionError("harness.exe not produced")
    return matches[0]


def parse_cli_output(output: str):
    summary_match = re.search(
        r"SUMMARY: PASS=(\d+) WARN=(\d+) FAIL=(\d+) -> (OK|FAIL)", output
    )
    if not summary_match:
        return None, []
    summary = (
        f"SUMMARY: PASS={summary_match.group(1)} WARN={summary_match.group(2)} "
        f"FAIL={summary_match.group(3)} -> {summary_match.group(4)}"
    )
    fails = []
    for line in output.splitlines():
        if line.startswith("[FAIL] "):
            fails.append(line[len("[FAIL] "):].split(":", 1)[0].strip())
    return summary, fails


class CompactFaceEmoPrecheckTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls._tmp = tempfile.TemporaryDirectory()
        cls.work = Path(cls._tmp.name)
        cls.harness = build_harness(cls.work / "harness")

    @classmethod
    def tearDownClass(cls):
        cls._tmp.cleanup()

    def make_case(self, name: str, mutation="baseline") -> Path:
        case = self.work / "cases" / name
        if case.exists():
            shutil.rmtree(case)
        _write_base(case)
        for item in ([mutation] if isinstance(mutation, str) else mutation):
            mutate(case, item)
        return case

    def run_cli(self, project: Path, *extra: str):
        proc = subprocess.run(
            [str(self.harness), str(project), *extra],
            capture_output=True,
            timeout=60,
        )
        output = proc.stdout.decode("utf-8", errors="replace")
        summary, fails = parse_cli_output(output)
        return proc.returncode, summary, fails, output, proc.stderr.decode("utf-8", errors="replace")

    def assert_case(self, mutation, extra, expected_exit, expected_summary, expected_fails):
        project = self.make_case(f"{mutation}-{len(extra)}", mutation)
        code, summary, fails, output, stderr = self.run_cli(project, *extra)
        self.assertEqual(code, expected_exit, output + stderr)
        self.assertEqual(summary, expected_summary, output)
        for check in expected_fails:
            self.assertIn(check, fails, output)
        if expected_exit != 0:
            self.assertEqual(sorted(fails), sorted(expected_fails), output)

    def test_baseline_default_policy_passes_with_warnings(self):
        self.assert_case("baseline", [], 0, "SUMMARY: PASS=17 WARN=2 FAIL=0 -> OK", [])

    def test_baseline_with_required_expressions_passes(self):
        self.assert_case("baseline", EXPECT, 0, "SUMMARY: PASS=21 WARN=2 FAIL=0 -> OK", [])

    def test_integration_mode_validates_targetavatar_path_and_blocks_mismatch(self):
        self.assert_case("targetavatar_path_synced", INTEGRATION, 0,
                         "SUMMARY: PASS=18 WARN=2 FAIL=0 -> OK", [])
        self.assert_case("baseline", INTEGRATION, 1,
                         "SUMMARY: PASS=17 WARN=2 FAIL=1 -> FAIL",
                         ["faceemo.av3setting.targetavatar_path"])

    def test_integration_mode_accepts_uuid_root_name_from_saved_variant(self):
        self.assert_case("targetavatar_root_uuid_synced", INTEGRATION, 0,
                         "SUMMARY: PASS=18 WARN=2 FAIL=0 -> OK", [])

    def test_integration_mode_allows_default_shell_but_blocks_user_unregistered_only(self):
        project = self.make_case("integration-default-shell", ("default_shell", "targetavatar_path_synced"))
        code, summary, fails, output, stderr = self.run_cli(project, *INTEGRATION)
        self.assertEqual(code, 0, output + stderr)
        self.assertEqual(summary, "SUMMARY: PASS=16 WARN=3 FAIL=0 -> OK", output)
        self.assertEqual(fails, [])
        self.assertIn("[WARN] menu.registered.nonempty: Registered is empty (default FaceEmo shell only)", output)

        project = self.make_case("integration-unregistered-only", ("unregistered_only", "targetavatar_path_synced"))
        code, summary, fails, output, stderr = self.run_cli(project, *INTEGRATION)
        self.assertEqual(code, 1, output + stderr)
        self.assertEqual(summary, "SUMMARY: PASS=16 WARN=2 FAIL=1 -> FAIL", output)
        self.assertEqual(fails, ["menu.registered.nonempty"], output)
        self.assertIn("Unregistered contains user expressions", output)

    def test_integration_mode_blocks_registered_user_expressions_without_animation(self):
        project = self.make_case(
            "integration-registered-empty-animation",
            ("registered_empty_animation", "targetavatar_path_synced"),
        )
        code, summary, fails, output, stderr = self.run_cli(project, *INTEGRATION)
        self.assertEqual(code, 1, output + stderr)
        self.assertEqual(summary, "SUMMARY: PASS=18 WARN=4 FAIL=2 -> FAIL", output)
        self.assertEqual(fails, ["menu.expression.registered", "menu.expression.registered"], output)
        self.assertIn("empty user expression", output)

    def test_integration_mode_allows_registered_default_face_mode_without_animation(self):
        project = self.make_case(
            "integration-default-face-neutral",
            ("existing_default_face_neutral", "targetavatar_path_synced"),
        )
        code, summary, fails, output, stderr = self.run_cli(project, *INTEGRATION)
        self.assertEqual(code, 0, output + stderr)
        self.assertEqual(summary, "SUMMARY: PASS=18 WARN=3 FAIL=0 -> OK", output)
        self.assertEqual(fails, [])
        self.assertIn("default-face mode", output)
        self.assertIn("[WARN] menu.Registered.animation:", output)
        self.assertIn("Neutral", output)

        code, summary, fails, output, stderr = self.run_cli(
            project, *INTEGRATION,
            "--expect-expression", "Neutral",
            "--expect-expression", "amused smirk",
            "--require-registered",
        )
        self.assertEqual(code, 0, output + stderr)
        self.assertEqual(summary, "SUMMARY: PASS=22 WARN=3 FAIL=0 -> OK", output)
        self.assertEqual(fails, [])

    def test_integration_mode_blocks_animation_less_registered_user_expression_alongside_animated(self):
        project = self.make_case(
            "integration-non-default-no-animation",
            ("registered_no_animation_non_default", "targetavatar_path_synced"),
        )
        code, summary, fails, output, stderr = self.run_cli(project, *INTEGRATION)
        self.assertEqual(code, 1, output + stderr)
        self.assertEqual(summary, "SUMMARY: PASS=18 WARN=3 FAIL=1 -> FAIL", output)
        self.assertEqual(fails, ["menu.expression.registered"], output)
        self.assertIn("empty user expression", output)

    def test_integration_mode_resolves_variant_component_reference_overrides(self):
        project = self.make_case("integration-variant-override", "variant_override_project")
        code, summary, fails, output, stderr = self.run_cli(
            project, "--avatar-prefab", VARIANT, *INTEGRATION)
        self.assertEqual(code, 0, output + stderr)
        self.assertEqual(summary, "SUMMARY: PASS=18 WARN=2 FAIL=0 -> OK", output)
        self.assertEqual(fails, [])
        self.assertIn(COPIED_PROJECT, output)

        project = self.make_case(
            "integration-variant-override-mismatch",
            "variant_override_project_mismatch",
        )
        code, summary, fails, output, stderr = self.run_cli(
            project, "--avatar-prefab", VARIANT, *INTEGRATION)
        self.assertEqual(code, 1, output + stderr)
        self.assertEqual(summary, "SUMMARY: PASS=17 WARN=2 FAIL=1 -> FAIL", output)
        self.assertEqual(fails, ["faceemo.av3setting.targetavatar_path"], output)
        self.assertIn(COPIED_PROJECT, output)
        self.assertIn("/GeneratedVariantAvatar", output)

    def test_integration_mode_keeps_undefined_fx_condition_params_as_warnings(self):
        project = self.make_case(
            "integration-fx-condition-params",
            ("fx_undefined_condition_params", "targetavatar_path_synced"),
        )
        code, summary, fails, output, stderr = self.run_cli(project, *INTEGRATION)
        self.assertEqual(code, 0, output + stderr)
        self.assertEqual(summary, "SUMMARY: PASS=18 WARN=3 FAIL=0 -> OK", output)
        self.assertEqual(fails, [])
        self.assertIn("[WARN] fx.condition_params:", output)
        for param in ("CN_EMOTE_SELECT_ONLY_LEFT", "CN_EMOTE_SELECT_ONLY_RIGHT", "CN_EMOTE_SELECT_PRIORITY_RIGHT"):
            self.assertIn(param, output)

    def test_integration_mode_accepts_restored_fx_condition_params(self):
        project = self.make_case(
            "integration-fx-condition-params-defined",
            ("fx_condition_params_defined", "targetavatar_path_synced"),
        )
        code, summary, fails, output, stderr = self.run_cli(project, *INTEGRATION)
        self.assertEqual(code, 0, output + stderr)
        self.assertEqual(summary, "SUMMARY: PASS=18 WARN=2 FAIL=0 -> OK", output)
        self.assertEqual(fails, [])
        self.assertNotIn("[WARN] fx.condition_params:", output)

    def test_integration_mode_accepts_generated_neutral_only_menu_without_fx_warning(self):
        project = self.make_case(
            "integration-auto-generated-neutral-only",
            ("auto_generated_neutral_only", "targetavatar_path_synced"),
        )
        code, summary, fails, output, stderr = self.run_cli(
            project, *INTEGRATION,
            "--expect-expression", "Neutral",
            "--require-registered",
        )
        self.assertEqual(code, 0, output + stderr)
        self.assertEqual(fails, [])
        self.assertNotIn("[WARN] fx.condition_params:", output)
        self.assertIn("default-face mode", output)
        self.assertIn("all 1 Registered mode display names appear in ExpressionsMenu controls", output)

    def test_source_fx_gesture_blocks_neutral_only_and_passes_with_imported_animation(self):
        project = self.make_case(
            "source-fx-gesture-neutral-only",
            ("source_fx_gesture", "auto_generated_neutral_only", "targetavatar_path_synced"),
        )
        code, summary, fails, output, stderr = self.run_cli(project, *INTEGRATION)
        self.assertEqual(code, 1, output + stderr)
        self.assertEqual(summary, "SUMMARY: PASS=18 WARN=3 FAIL=1 -> FAIL", output)
        self.assertEqual(fails, ["menu.expression.source_fx_imported"], output)
        self.assertIn("source FX has 1 face-motion gesture transition(s)", output)
        self.assertIn("Face Emo 1.7.0 importer must preserve source gesture expressions", output)
        api = subprocess.run(
            [str(self.harness), "--api", str(project), VARIANT, "", ""],
            capture_output=True,
            timeout=60,
        )
        payload = json.loads(api.stdout.decode("utf-8-sig"))
        critical = [f for f in payload["findings"] if f["level"] == "FAIL"]
        self.assertEqual([f["check"] for f in critical], ["menu.expression.source_fx_imported"])
        self.assertIn("Neutralのみの自動初期化", critical[0]["guidance"])

        project = self.make_case(
            "source-fx-gesture-animated",
            ("source_fx_gesture", "targetavatar_path_synced"),
        )
        code, summary, fails, output, stderr = self.run_cli(project, *INTEGRATION)
        self.assertEqual(code, 0, output + stderr)
        self.assertEqual(summary, "SUMMARY: PASS=19 WARN=2 FAIL=0 -> OK", output)
        self.assertEqual(fails, [])
        self.assertIn("[PASS] menu.expression.source_fx_imported: source FX has 1 face-motion gesture transition(s); "
                      "Registered contains 2 animated expression mode(s)", output)

    def test_source_fx_viseme_only_curves_are_not_counted_as_face_gestures(self):
        project = self.make_case(
            "source-fx-viseme-only-neutral",
            ("source_fx_viseme_only", "auto_generated_neutral_only", "targetavatar_path_synced"),
        )
        code, summary, fails, output, stderr = self.run_cli(project, *INTEGRATION)
        self.assertEqual(code, 0, output + stderr)
        self.assertEqual(summary, "SUMMARY: PASS=18 WARN=3 FAIL=0 -> OK", output)
        self.assertEqual(fails, [])
        self.assertNotIn("menu.expression.source_fx_imported", output)

        project = self.make_case(
            "source-fx-viseme-only-baseline",
            ("source_fx_viseme_only", "targetavatar_path_synced"),
        )
        code, summary, fails, output, stderr = self.run_cli(project, *INTEGRATION)
        self.assertEqual(code, 0, output + stderr)
        self.assertEqual(summary, "SUMMARY: PASS=18 WARN=2 FAIL=0 -> OK", output)
        self.assertEqual(fails, [])
        self.assertNotIn("menu.expression.source_fx_imported", output)

    def test_duplicate_launcher_blocks(self):
        self.assert_case("duplicate_launcher", [], 1,
                         "SUMMARY: PASS=16 WARN=2 FAIL=1 -> FAIL", ["faceemo.launcher.duplicate"])

    def test_missing_ma_parameters_blocks(self):
        self.assert_case("missing_ma_parameters", [], 1,
                         "SUMMARY: PASS=16 WARN=2 FAIL=1 -> FAIL", ["faceemoprefab.parameters"])

    def test_mixed_write_defaults_blocks(self):
        self.assert_case("mixed_write_defaults", [], 1,
                         "SUMMARY: PASS=16 WARN=2 FAIL=1 -> FAIL", ["fx.write_defaults"])

    def test_undefined_menu_parameter_blocks(self):
        self.assert_case("undefined_menu_parameter", [], 1,
                         "SUMMARY: PASS=16 WARN=2 FAIL=1 -> FAIL", ["menu.parameters.defined"])

    def test_missing_target_avatar_blocks(self):
        self.assert_case("missing_targetavatar", [], 1,
                         "SUMMARY: PASS=16 WARN=2 FAIL=2 -> FAIL",
                         ["faceemo.av3setting.targetavatar", "prefab.targetavatar"])

    def test_blendshape_sync_bad_bindings_blocks(self):
        self.assert_case("blendshape_sync_bad", [], 1,
                         "SUMMARY: PASS=17 WARN=2 FAIL=1 -> FAIL", ["blendshape.serialized_bindings"])

    def test_variant_parent_descriptor_chain_resolves(self):
        self.assert_case("variant_parent_resolves", CHILD_ARGS + EXPECT, 0,
                         "SUMMARY: PASS=21 WARN=2 FAIL=0 -> OK", [])

    def test_variant_grandparent_descriptor_chain_resolves(self):
        self.assert_case("variant_grandparent_resolves", CHILD_ARGS + EXPECT, 0,
                         "SUMMARY: PASS=21 WARN=2 FAIL=0 -> OK", [])

    def test_variant_parent_missing_fileid_blocks(self):
        self.assert_case("variant_parent_missing_fileid", CHILD_ARGS + EXPECT, 1,
                         "SUMMARY: PASS=20 WARN=2 FAIL=1 -> FAIL", ["prefab.targetavatar"])

    def test_variant_parent_broken_source_guid_blocks(self):
        self.assert_case("variant_parent_broken", [], 1,
                         "SUMMARY: PASS=16 WARN=2 FAIL=1 -> FAIL", ["prefab.targetavatar"])

    def test_registered_empty_animation_blocks_with_expected_expressions(self):
        self.assert_case(
            "registered_empty_animation", EXPECT, 1,
            "SUMMARY: PASS=19 WARN=4 FAIL=2 -> FAIL",
            ["menu.expression.registered", "menu.expression.registered"],
        )

    def test_unregistered_only_blocks_with_expected_expressions(self):
        self.assert_case(
            "unregistered_only", EXPECT, 1,
            "SUMMARY: PASS=17 WARN=2 FAIL=3 -> FAIL",
            ["menu.registered.nonempty", "menu.expression.registered", "menu.expression.registered"],
        )

    def test_result_json_visual_qa_checks_are_enforced(self):
        project = self.make_case("result-ok", "baseline")
        result = write_result_json(project)
        code, summary, fails, output, stderr = self.run_cli(project, "--result-json", str(result))
        self.assertEqual(code, 0, output + stderr)
        self.assertEqual(summary, "SUMMARY: PASS=19 WARN=2 FAIL=0 -> OK")
        self.assertEqual(fails, [])

        project = self.make_case("result-critical", "baseline")
        result = write_result_json(project, checks=[{
            "code": "blendshape_sync_mismatch", "severity": "critical", "summary": "bad",
        }])
        code, summary, fails, output, _ = self.run_cli(project, "--result-json", str(result))
        self.assertEqual(code, 1, output)
        self.assertEqual(summary, "SUMMARY: PASS=18 WARN=2 FAIL=1 -> FAIL")
        self.assertEqual(fails, ["qa.visual_checks"])

        project = self.make_case("result-stale", "baseline")
        result = write_result_json(project, sha="0" * 64)
        code, summary, fails, output, _ = self.run_cli(project, "--result-json", str(result))
        self.assertEqual(code, 1, output)
        self.assertEqual(summary, "SUMMARY: PASS=18 WARN=2 FAIL=1 -> FAIL")
        self.assertEqual(fails, ["qa.output_hash"])

        project = self.make_case("result-path", "baseline")
        result = write_result_json(project, output_path="Assets/Test/Other.prefab")
        code, summary, fails, output, _ = self.run_cli(project, "--result-json", str(result))
        self.assertEqual(code, 1, output)
        self.assertEqual(summary, "SUMMARY: PASS=19 WARN=2 FAIL=1 -> FAIL")
        self.assertEqual(fails, ["qa.output_match"])

    def test_csharp_api_exposes_japanese_guidance_and_target_path(self):
        project = self.make_case("api-guidance", "duplicate_launcher")
        proc = subprocess.run(
            [str(self.harness), "--api", str(project), VARIANT, "", ""],
            capture_output=True,
            timeout=60,
        )
        payload = json.loads(proc.stdout.decode("utf-8-sig"))
        self.assertEqual(proc.returncode, 1)
        self.assertEqual(payload["exit_code"], 1)
        self.assertEqual(payload["fail"], 1)
        critical = [f for f in payload["findings"] if f["level"] == "FAIL"]
        self.assertEqual([f["check"] for f in critical], ["faceemo.launcher.duplicate"])
        self.assertEqual(critical[0]["file"], VARIANT)
        self.assertEqual(critical[0]["field"], "FaceEmoLauncherComponent")
        self.assertIn("ランチャー", critical[0]["guidance"])

    def test_optional_real_kit_parity_when_kit_is_available(self):
        kit_dir = os.environ.get("FACEEMO_PRECHECK_KIT_DIR")
        if not kit_dir:
            self.skipTest("set FACEEMO_PRECHECK_KIT_DIR to compare against the read-only kit")
        kit_root = Path(kit_dir)
        script = kit_root / "faceemo_precheck.py"
        fixtures = kit_root / "verification-fixtures"
        if not script.is_file() or not fixtures.is_dir():
            self.skipTest("FACEEMO_PRECHECK_KIT_DIR does not contain the kit and fixtures")
        cases = [
            ("registered_ok", EXPECT),
            ("unregistered_only", EXPECT),
            ("duplicate_launcher", []),
            ("missing_ma_parameters", []),
            ("mixed_write_defaults", []),
            ("undefined_menu_parameter", []),
            ("missing_targetavatar", []),
            ("registered_empty_animation", EXPECT),
            ("blendshape_sync_bad", []),
            ("variant_parent_resolves", CHILD_ARGS + EXPECT),
            ("variant_grandparent_resolves", CHILD_ARGS + EXPECT),
            ("variant_parent_missing_fileid", CHILD_ARGS + EXPECT),
            ("variant_parent_broken", []),
        ]
        for fixture, extra in cases:
            project = fixtures / fixture
            py = subprocess.run([sys.executable, str(script), str(project), *extra],
                                capture_output=True, timeout=60)
            py_out = py.stdout.decode("utf-8", errors="replace")
            py_summary, py_fails = parse_cli_output(py_out)
            output = self.run_cli(project, *extra)
            code, summary, fails = output[0], output[1], output[2]
            self.assertEqual(code, py.returncode, fixture)
            self.assertEqual(summary, py_summary, fixture)
            self.assertEqual(fails, py_fails, fixture)


class FaceEmoPrecheckIntegrationContractTests(unittest.TestCase):
    def test_batch_runs_precheck_before_cau_registration_and_writes_structured_failure(self):
        batch = (ROOT / "unity" / "Editor" / "Batch.cs").read_text(encoding="utf-8")
        checker = (ROOT / "unity" / "Editor" / "KaihenFaceEmoPrecheck.cs").read_text(encoding="utf-8")
        self.assertIn(KIT_SHA256, checker)
        self.assertNotIn("using UnityEngine", checker)
        self.assertNotIn("using UnityEditor", checker)
        precheck_call = batch.index("KaihenFaceEmoPrecheck.Check(new FaceEmoPrecheckOptions")
        cau_create = batch.index("AssetDatabase.CreateAsset(setting, cau)")
        self.assertLess(precheck_call, cau_create)
        self.assertIn('"faceemo_precheck_pending"', batch)
        self.assertIn('"faceemo_precheck_failed"', batch)
        self.assertIn('result.faceemo_precheck_status = "passed"', batch)
        self.assertIn("KaihenFaceEmoPrecheck.JapaneseGuidance(f)", batch)
        self.assertIn('string.Equals(result.faceemo_precheck_status, "failed"', batch)
        fail_block = batch[batch.index('precheckReceipt.state = "faceemo_precheck_failed"'):]
        self.assertLess(
            batch.index('precheckReceipt.state = "faceemo_precheck_failed"'),
            cau_create,
        )
        self.assertIn("faceemo_precheck_checks = failChecks", fail_block)

    def test_batch_syncs_owned_targetavatar_path_and_enables_integration_flags(self):
        batch = (ROOT / "unity" / "Editor" / "Batch.cs").read_text(encoding="utf-8")
        checker = (ROOT / "unity" / "Editor" / "KaihenFaceEmoPrecheck.cs").read_text(encoding="utf-8")
        self.assertIn("ValidateTargetAvatarPath = true", batch)
        self.assertIn("DistinguishDefaultShell = true", batch)
        self.assertIn("if (faceEmoSetup != null", batch)
        self.assertIn('TargetAvatarPath = "/" + savedRootName', batch)
        self.assertIn("PreserveExistingFaceEmoSetup", batch)
        self.assertIn("AssetDatabase.CopyAsset(sourcePath, destPath)", batch)
        self.assertIn("PrefabUtility.RecordPrefabInstancePropertyModifications(component)", batch)
        binding = (ROOT / "unity" / "Editor" / "KaihenFaceEmoBinding.cs").read_text(encoding="utf-8")
        self.assertIn("if (!inPrefabStage) {", binding)
        self.assertIn("!inPrefabStage && repo != null && repo.SerializableMenu != null", binding)
        self.assertIn("BuildPrefabFieldOverrides", checker)
        self.assertIn("ChangeDefaultFace", checker)
        save_idx = batch.index("var saved = PrefabUtility.SaveAsPrefabAsset(instance, output")
        sync_idx = batch.index('TargetAvatarPath = "/" + savedRootName')
        precheck_idx = batch.index("KaihenFaceEmoPrecheck.Check(new FaceEmoPrecheckOptions")
        cau_create = batch.index("AssetDatabase.CreateAsset(setting, cau)")
        preserve_idx = batch.index("static FaceEmoSetupResult PreserveExistingFaceEmoSetup")
        copy_track_idx = batch.index("createdAssets.Add(projectFolder);", preserve_idx)
        output_track_idx = batch.index("createdAssets.Add(output);")
        self.assertLess(copy_track_idx, save_idx)
        self.assertLess(save_idx, output_track_idx)
        self.assertLess(save_idx, sync_idx)
        self.assertLess(sync_idx, precheck_idx)
        self.assertLess(precheck_idx, cau_create)
        self.assertIn("--validate-target-avatar-path", checker)
        self.assertIn("--distinguish-default-shell", checker)
        self.assertIn("Item 241 (BUG10)", checker)
        self.assertIn("TemplateFxGenerator.RemoveParameters()", checker)
        self.assertIn("report.Warn(\"fx.condition_params\"", checker)

    def test_batch_auto_faceemo_registers_neutral_and_restores_fx_condition_params(self):
        batch = (ROOT / "unity" / "Editor" / "Batch.cs").read_text(encoding="utf-8")
        checker = (ROOT / "unity" / "Editor" / "KaihenFaceEmoPrecheck.cs").read_text(encoding="utf-8")
        preserve_idx = batch.index("static FaceEmoSetupResult PreserveExistingFaceEmoSetup")
        ensure_idx = batch.index("static FaceEmoSetupResult EnsureFaceEmoSetup")
        preserve_block = batch[preserve_idx:ensure_idx]
        auto_block = batch[ensure_idx:]
        self.assertIn('const string FaceEmoNeutralModeDisplayName = "Neutral";', batch)
        self.assertIn("var neutralModeId = menu.AddMode(Suzuryg.FaceEmo.Domain.Menu.RegisteredId);", auto_block)
        self.assertIn("changeDefaultFace: true,", auto_block)
        self.assertIn("displayName: FaceEmoNeutralModeDisplayName,", auto_block)
        self.assertIn("useAnimationNameAsDisplayName: false);", auto_block)
        self.assertIn(
            'menuRepository.Save(string.Empty, menu, "KaihenFactory initial Neutral expression");',
            auto_block,
        )
        self.assertIn("var menuAsset = menuComponent.SerializableMenu;", auto_block)
        self.assertIn('AddFaceEmoSubAsset(menuAsset, project, "SerializableMenu");', auto_block)
        self.assertIn("menuAsset.Save(menu, isAsset: true);", auto_block)
        self.assertIn("EnsureFaceEmoGeneratedNeutralMenu(rootObject);", auto_block)
        self.assertIn("EnsureFaceEmoGeneratedFxParameters(rootObject);", auto_block)
        self.assertIn('parameterName, "SYNC_EM_EMOTE"', batch)
        self.assertIn("nameProperty.stringValue = FaceEmoNeutralModeDisplayName;", batch)
        self.assertIn("controller.AddParameter(new AnimatorControllerParameter", batch)
        self.assertIn("type = AnimatorControllerParameterType.Bool,", batch)
        self.assertIn("defaultBool = false,", batch)
        for param in (
            "CN_EMOTE_SELECT_PRIORITY_RIGHT",
            "CN_EMOTE_SELECT_ONLY_LEFT",
            "CN_EMOTE_SELECT_ONLY_RIGHT",
        ):
            self.assertIn('"' + param + '"', batch)
            self.assertIn(param, checker)
            self.assertNotIn(param, preserve_block)
        # Existing user Face Emo setups must never receive auto-registration or
        # generated-artifact rewrites.
        self.assertNotIn("menu.AddMode", preserve_block)
        # Issue #64: the only write allowed on the preserved path is paging the
        # KaihenFactory copy of the setup (never the user's source assets). It must
        # live in PageFaceEmoPreservedExpressionMenu, and that helper must not add modes.
        page_start = batch.index("static int PageFaceEmoPreservedExpressionMenu(")
        page_end = batch.index("\n        }\n", page_start)
        page_helper = batch[page_start:page_end]
        self.assertIn(page_helper, preserve_block)
        self.assertNotIn("menuRepository.Save", preserve_block.replace(page_helper, ""))
        self.assertNotIn("menu.AddMode", page_helper)
        self.assertNotIn("EnsureFaceEmoGeneratedNeutralMenu", preserve_block)
        self.assertNotIn("EnsureFaceEmoGeneratedFxParameters", preserve_block)
        generate_idx = auto_block.index("installer.Container.Resolve<IFxGenerator>().Generate(menu, new HashSet<string>())")
        neutral_idx = auto_block.index("EnsureFaceEmoGeneratedNeutralMenu(rootObject);")
        fx_idx = auto_block.index("EnsureFaceEmoGeneratedFxParameters(rootObject);")
        save_idx = auto_block.index("AssetDatabase.SaveAssets();", fx_idx)
        self.assertLess(generate_idx, neutral_idx)
        self.assertLess(neutral_idx, fx_idx)
        self.assertLess(fx_idx, save_idx)

    def test_item300_imports_source_fx_before_neutral_and_fails_closed(self):
        batch = (ROOT / "unity" / "Editor" / "Batch.cs").read_text(encoding="utf-8")
        checker = (ROOT / "unity" / "Editor" / "KaihenFaceEmoPrecheck.cs").read_text(encoding="utf-8")
        preserve_idx = batch.index("static FaceEmoSetupResult PreserveExistingFaceEmoSetup")
        ensure_idx = batch.index("static FaceEmoSetupResult EnsureFaceEmoSetup")
        preserve_end = batch.index("sealed class FaceEmoImportOutcome", preserve_idx)
        preserve_block = batch[preserve_idx:preserve_end]
        auto_block = batch[ensure_idx:]
        self.assertNotIn("ImportFaceEmoSourceFx", preserve_block)
        import_call = auto_block.index("ImportFaceEmoSourceFx(")
        neutral_add = auto_block.index("var neutralModeId = menu.AddMode(")
        self.assertLess(import_call, neutral_add)
        import_fn = batch[batch.index("static FaceEmoImportOutcome ImportFaceEmoSourceFx"):ensure_idx]
        optional_idx = import_fn.index("importOptionalClipsMethod.Invoke")
        patterns_idx = import_fn.index("importExpressionPatternsMethod.Invoke")
        self.assertLess(optional_idx, patterns_idx)
        self.assertIn("forceBlinkDisableProperty.SetValue(importer, importedBlink != null", import_fn)
        parent_track = import_fn.index("createdAssets.Add(importedParent)")
        child_track = import_fn.index("createdAssets.Add(importedDir)")
        ctor_idx = import_fn.index("importerConstructor.Invoke")
        self.assertLess(parent_track, child_track)
        self.assertLess(child_track, ctor_idx)
        self.assertIn("PruneMissingImportedTracking", import_fn)
        self.assertIn("ImportExpressionPatterns", import_fn)
        self.assertIn("Face Emo 1.7.0", import_fn)
        self.assertIn("sourceTransitionCount", import_fn)
        self.assertIn("アニメーション付きブランチ", import_fn)
        self.assertIn("DEFAULT FACE", import_fn)
        self.assertIn("Neutralのみの自動初期化にはフォールバックしません", import_fn)
        self.assertIn("warnings.AddRange(faceEmoSetup.Warnings);", batch)
        self.assertIn("ImportedModeCount", batch)
        self.assertIn("ImportedBranchCount", batch)
        self.assertIn("SourceGestureTransitionCount", batch)
        # Item 212 must use imported branch animations as real expression presets.
        self.assertIn("HasFaceEmoBranchAnimation", batch)
        self.assertIn("AddFaceEmoBranchExpressionCandidates", batch)
        self.assertIn('"_branch_"', batch)
        self.assertIn("mode.ChangeDefaultFace", batch)
        # Precheck detects source FX gestures and rejects Neutral-only output.
        self.assertIn('"menu.expression.source_fx_imported"', checker)
        self.assertIn("ParseSourceFaceMotionGestureTransitions", checker)
        self.assertIn("MotionRefHasNonVisemeFaceCurve", checker)
        self.assertIn('"vrc.v_"', checker)
        self.assertIn("VisemeBlendShapes", checker)
        self.assertIn("Face Emo 1.7.0 importer must preserve source gesture expressions", checker)

    def test_python_and_rust_classify_faceemo_precheck_failure(self):
        checks = [{
            "code": "prefab.targetavatar",
            "severity": "critical",
            "summary": "対象アバター参照を解決できません",
            "path": VARIANT,
            "field": "RestorationCheckpoint.TargetAvatar",
        }]
        classified = kaihen.classify_runtime_error(
            "Unity Batchmode",
            kaihen.FaceEmoPrecheckFailedError("Face Emo事前チェック不合格", checks),
            "Unity Batchmode: FaceEmoPrecheckFailedError",
        )
        self.assertEqual(classified["error_code"], "faceemo_precheck_failed")
        self.assertIn("Face Emo", classified["resume_condition"])
        row = classified["missing_prerequisites"][0]
        self.assertEqual(row["kind"], "faceemo_precheck_failed")
        self.assertEqual(row["target"], "prefab.targetavatar")
        self.assertEqual(row["referrers"], [VARIANT + ":RestorationCheckpoint.TargetAvatar"])

        fallback = kaihen.classify_runtime_error(
            "Unity Batchmode",
            kaihen.FaceEmoPrecheckFailedError("FACEEMO_FALLBACK", []),
            "message",
        )["missing_prerequisites"][0]
        self.assertEqual(fallback["summary"], "FACEEMO_FALLBACK")

        python_source = (ROOT / "src" / "kaihenfactory" / "kaihen.py").read_text(encoding="utf-8")
        rust_source = (ROOT / "src" / "kaihen_runtime" / "actions.rs").read_text(encoding="utf-8")
        self.assertIn("FaceEmoPrecheckFailedError", python_source)
        self.assertIn('== "faceemo_precheck_failed"', python_source)
        self.assertIn("ActionError::FaceEmoPrecheckFailed", rust_source)
        self.assertIn('== Some("faceemo_precheck_failed")', rust_source)

    def test_dbt_mart_issues_has_japanese_faceemo_precheck_summary(self):
        sql = (ROOT / "dbt" / "models" / "marts" / "mart_issues.sql").read_text(encoding="utf-8")
        self.assertIn("l.canonical_code = 'faceemo_precheck_failed'", sql)
        self.assertIn("Face Emoの生成物", sql)

    def test_python_completed_batch_never_recovers_failed_precheck_receipt(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            unity = root / "unity"
            data = unity / "Library/KaihenFactory"
            reqs = unity / ".kaihenfactory/requests"
            results = unity / ".kaihenfactory/results"
            for directory in (root / "booth", data, reqs, results, unity / ".kaihenfactory/events", unity / "Assets/Avatar"):
                directory.mkdir(parents=True, exist_ok=True)
            (unity / "Assets/Avatar/Avatar.prefab").write_text("prefab", encoding="utf-8")
            sid = str(uuid.uuid4())
            req = {
                "selection_id": sid,
                "decision": "accepted",
                "avatar_product_key": "local:b1",
                "avatar_prefab_guid": "a" * 32,
                "avatar_package": None,
                "items": [],
                "avatar_name": "Face Emo A",
                "platforms": ["windows"],
                "upload_mode": "new",
                "visibility": "private",
                "public_confirmed": False,
                "fit_mode": "native",
                "compatibility_confirmed": False,
                "compatibility_source": "avatar_only",
            }
            (reqs / f"{sid}.json").write_text(json.dumps(req), encoding="utf-8")
            req_hash = kaihen.request_hash(req)
            kaihen.save_unity_resume_receipt(
                data,
                {"attempt_id": str(uuid.uuid4()), "selection_id": sid, "request_hash": req_hash},
                ["Assets/Avatar/Avatar.prefab"],
            )
            output_prefab, out_cau = kaihen.output_paths(sid)

            def fake_subprocess_run(cmd, **kwargs):
                active = json.loads((data / "active-attempt.json").read_text(encoding="utf-8"))
                response = {
                    "attempt_id": active["attempt_id"],
                    "selection_id": sid,
                    "request_hash": active["request_hash"],
                    "state": "faceemo_precheck_failed",
                    "faceemo_precheck_status": "failed",
                    "faceemo_precheck_summary": "Face Emo事前チェック不合格 (1件): 対象アバター参照を解決できません",
                    "faceemo_precheck_checks": [{
                        "code": "prefab.targetavatar",
                        "severity": "critical",
                        "summary": "Face Emoの対象アバター参照を解決できません: missing",
                        "path": VARIANT,
                        "field": "RestorationCheckpoint.TargetAvatar",
                    }],
                    "output_prefab_path": "",
                    "upload_setting_id": "",
                }
                (data / "batch-result.json").write_text(json.dumps(response), encoding="utf-8")
                raise subprocess.CalledProcessError(1, cmd)

            mutated = {"mutated": False}

            def lookup_issues(_selection_id, _request_hash):
                return [("issue-1", "evt-1", "Unity Batchmode", "unity_batchmode_failed",
                         (), None, "hash", "再開")]

            with mock.patch.object(kaihen, "editor", return_value=Path("Unity.exe")), \
                 mock.patch.object(kaihen, "check_platform_support", return_value={"windows": True}), \
                 mock.patch.object(kaihen, "deploy"), \
                 mock.patch.object(kaihen, "import_prefabs") as mock_import, \
                 mock.patch.object(kaihen.subprocess, "run", side_effect=fake_subprocess_run):
                ok = kaihen.run(
                    root / "booth",
                    unity,
                    data,
                    lambda _g: [],
                    lookup_issues,
                    lambda _r: None,
                    db_dir=root / "db",
                    selection_ids=[sid],
                    unity_only=True,
                    mutated_out=mutated,
                )
            self.assertFalse(ok)
            mock_import.assert_not_called()
            self.assertFalse((results / f"{sid}.json").exists())
            events = [json.loads(p.read_text(encoding="utf-8"))
                      for p in (unity / ".kaihenfactory/events").glob("*.json")]
            failures = [e for e in events if e.get("error_code") == "faceemo_precheck_failed"]
            self.assertTrue(failures, events)
            event = failures[-1]
            self.assertIn("Face Emo", event.get("resume_condition", ""))
            self.assertEqual(
                event["missing_prerequisites"][0]["referrers"],
                [VARIANT + ":RestorationCheckpoint.TargetAvatar"],
            )
            self.assertEqual(event.get("selection_id"), sid)

            # Even a forged later receipt with cau_registered cannot revive a failed check.
            output_guid = "c" * 32
            for rel, data_bytes in (
                (output_prefab, b"prefab"),
                (output_prefab + ".meta", f"fileFormatVersion: 2\nguid: {output_guid}\n".encode()),
                (out_cau, b"cau"),
                (out_cau + ".meta", b"fileFormatVersion: 2\nguid: " + b"d" * 32 + b"\n"),
            ):
                target = unity / rel
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(data_bytes)
            forged = {
                "attempt_id": str(uuid.uuid4()),
                "selection_id": sid,
                "request_hash": req_hash,
                "state": "cau_registered",
                "output_prefab_path": output_prefab,
                "upload_setting_id": out_cau,
                "output_prefab_guid": output_guid,
                "output_sha256": hashlib.sha256((unity / output_prefab).read_bytes()).hexdigest(),
                "output_meta_sha256": hashlib.sha256((unity / (output_prefab + ".meta")).read_bytes()).hexdigest(),
                "setting_sha256": hashlib.sha256((unity / out_cau).read_bytes()).hexdigest(),
                "setting_meta_sha256": hashlib.sha256((unity / (out_cau + ".meta")).read_bytes()).hexdigest(),
                "faceemo_precheck_status": "failed",
            }
            forged_path = root / "forged.json"
            forged_path.write_text(json.dumps(forged), encoding="utf-8")
            with self.assertRaises(ValueError):
                kaihen.completed_batch(unity, forged_path, forged)


if __name__ == "__main__":
    unittest.main()
