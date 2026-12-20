with events as (
    select distinct *, coalesce(try_cast(occurred_at as timestamptz),
        to_timestamp(occurred_at_epoch_ms / 1000.0)) as event_at
    from {{ ref('stg_local__events') }}
), normalized as (
    select *,
        case
            when nullif(trim(coalesce(error_code, '')), '') is not null then trim(error_code)
            when strpos(lower(coalesce(symptom, '')), 'missing script dependency guid') > 0 then 'missing_script_dependency_guids'
            when strpos(lower(coalesce(symptom, '')), 'missing dependency guid') > 0 then 'missing_dependency_guids'
            when strpos(lower(coalesce(symptom, '')), 'another local writer holds the lock') > 0 then 'writer_lock_busy'
            when strpos(lower(coalesce(symptom, '')), 'visual qa failed') > 0 then 'visual_qa_failed'
            when strpos(lower(coalesce(symptom, '')), 'close unity editor first') > 0 then 'unity_editor_open'
            when strpos(lower(coalesce(symptom, '')), 'no valid unity editor license') > 0
              or strpos(lower(coalesce(symptom, '')), 'license is not active') > 0 then 'unity_license_inactive'
            when strpos(lower(coalesce(symptom, '')), 'guid already exists at a different path') > 0 then 'guid_path_collision'
            when strpos(lower(coalesce(symptom, '')), 'conflicting dependency candidates for guid') > 0
              or strpos(coalesce(symptom, ''), '依存アセットの候補が複数あり') > 0 then 'conflicting_dependency_candidates'
            when strpos(lower(coalesce(symptom, '')), 'manual import required for asset type') > 0 then 'unsupported_asset_type'
            when strpos(lower(coalesce(symptom, '')), 'existing asset content conflict') > 0 then 'existing_asset_content_conflict'
            when strpos(lower(coalesce(symptom, '')), 'existing importer mismatch') > 0 then 'existing_importer_mismatch'
            when strpos(lower(coalesce(symptom, '')), 'missing ancestor folder metadata') > 0 then 'missing_ancestor_folder_metadata'
            when strpos(lower(coalesce(symptom, '')), 'orphan meta:') > 0 then 'orphan_meta'
            when stage = 'Unity Batchmode' and strpos(lower(coalesce(symptom, '')), '終了コード') > 0 then 'unity_batchmode_failed'
            when stage = 'VPM依存・Unity拡張の準備' then 'vpm_dependency_error'
            else null
        end as canonical_code
    from events
), observed as (
    select *,
        sha256(to_json(struct_pack(kind := event_type, scope := selection_id,
            stage := stage, target := target_guid, platform := platform,
            signature := coalesce(nullif(error_code, ''), symptom)))) as legacy_problem_key,
        sha256(to_json(struct_pack(kind := event_type, scope := selection_id,
            stage := stage, target := target_guid, platform := platform,
            signature := coalesce(canonical_code, regexp_replace(lower(trim(coalesce(symptom, ''))), '\s+', ' ', 'g'))))) as problem_key,
        coalesce(attempt_id, event_id) as occurrence_key
    from normalized where event_type in ('error', 'crash', 'issue', 'warning')
), occurrences as (
    select * from observed
    qualify row_number() over (
        partition by problem_key, occurrence_key order by event_at desc nulls last, event_id desc
    ) = 1
), summary as (
    select problem_key, count(*) as occurrences, min(event_at) as first_seen, max(event_at) as last_seen
    from occurrences group by problem_key
), latest as (
    select * from occurrences qualify row_number() over (
        partition by problem_key order by event_at desc nulls last, event_id desc
    ) = 1
), fixes as (
    select o.problem_key, o.occurrence_key, r.event_id as resolution_event_id,
        r.event_at as resolved_at, r.cause, r.resolution, r.evidence, r.source
    from normalized r
    join observed o on (r.issue_id = o.problem_key or r.issue_id = o.legacy_problem_key)
                   and r.occurrence_event_id = o.event_id
    where r.event_type = 'resolution' and r.resolution_result = 'success'
      and nullif(trim(r.resolution), '') is not null
      and nullif(trim(r.evidence), '') is not null
      and nullif(trim(r.source), '') is not null
      and r.event_at >= o.event_at
    qualify row_number() over (
        partition by o.problem_key order by o.event_at desc nulls last, r.event_at desc, r.event_id desc
    ) = 1
), selection_retired as (
    select l.problem_key,
        nullif(trim(coalesce(l.selection_id, '')), '') is not null
        and not exists (
            select 1 from {{ ref('stg_local__requests') }} r
            where r.selection_id = l.selection_id
              and r.is_current is true
              and r.decision = 'accepted'
        ) as is_retired
    from latest l
)
select l.problem_key as issue_id, l.event_type, l.selection_id, l.stage, l.target_guid, l.platform,
    l.symptom, coalesce(nullif(l.error_code, ''), l.canonical_code) as error_code,
    s.occurrences, s.first_seen, s.last_seen, l.event_id as last_event_id,
    l.request_hash, l.missing_guids, l.script_guids, l.referenced_by,
    l.missing_prerequisites, l.resume_condition, l.condition_hash,
    case
        when l.event_type = 'warning' and l.canonical_code = 'missing_non_script_dependency_guids'
            then '旧SDK・非スクリプト依存の欠損を警告して取り込みました'
        when l.event_type = 'warning' and l.canonical_code = 'existing_yaml_asset_reused'
            then '同一GUID・パス・Importerの既存YAMLアセットを保持して再利用しました'
        when l.canonical_code = 'missing_script_dependency_guids'
            then '衣装やアバターに必要なUnityスクリプト・シェーダー (依存プログラム) が見つかりません'
        when l.canonical_code = 'missing_dependency_guids'
            then '衣装やアバターに必要な付属データ・画像 (依存アセット) が見つかりません'
        when l.canonical_code = 'writer_lock_busy'
            then '別の処理が実行中だったため、改変を開始できませんでした'
        when l.canonical_code = 'visual_qa_failed'
            then '4アングル試着の外観チェックで、マテリアル未設定・シェーダー異常などの不具合を検出しました'
        when l.canonical_code = 'unity_editor_open'
            then 'Unity Editorを閉じてから実行してください'
        when l.canonical_code = 'unity_license_inactive'
            then 'Unityライセンスが未認証です（「環境・詳細」からUnity Hubを開いてサインインしてください）'
        when l.canonical_code = 'guid_path_collision'
            then '同じ識別IDの別ファイルが既にUnity内に存在するため安全停止しました'
        when l.canonical_code = 'conflicting_dependency_candidates'
            then '必要な依存データの候補が複数あり衝突しています'
        when l.canonical_code = 'unsupported_asset_type'
            then '自動取り込み非対応のファイル形式が含まれています'
        when l.canonical_code = 'existing_asset_content_conflict'
            then '既存ファイルと内容が異なるため上書きを停止しました'
        when l.canonical_code = 'existing_importer_mismatch'
            then '既存ファイルと読み込み設定の種類が一致しません'
        when l.canonical_code = 'checkpoint_user_modified'
            then '失敗後に手動でファイルが変更されたため安全停止しました'
        when l.canonical_code = 'interrupted_attempt'
            then '前回中断した改変の未完了変更を安全に元に戻しました'
        when l.canonical_code = 'vpm_dependency_error'
            then 'Unity用ツール (VPM) の準備に失敗しました（「足りない準備を自動修復」をお試しください）'
        when l.canonical_code = 'unity_batchmode_failed'
            then 'Unityでのアバター作成中にエラーが発生しました（エラーログを確認してください）'
        when l.canonical_code = 'faceemo_precheck_failed'
            then 'Face Emoの生成物（出力Prefab・ExMenu・FX・FaceEmoProject）が事前チェックで不合格になりました'
        when nullif(trim(coalesce(l.symptom, '')), '') is null then '診断詳細がありません'
        when l.stage = 'BOOTH資産の取り込み' then 'BOOTH資産の取り込みに失敗しました'
        else '処理中に問題が発生しました'
    end as symptom_summary,
    case
        when strpos(lower(coalesce(l.symptom, '')), 'missing dependency guid') > 0
            then substring(l.symptom, strpos(lower(l.symptom), 'missing dependency guid'))
        else l.symptom
    end as symptom_detail,
    case
        when l.stage = 'kaihen' then '改変処理'
        when nullif(trim(coalesce(l.stage, '')), '') is null then '段階不明'
        else l.stage
    end as stage_label,
    l.source as occurrence_source,
    coalesce((
        select list(struct_pack(
            entry_id := k.entry_id,
            source_url := k.source_url,
            source_title := k.source_title,
            published_at := k.published_at,
            updated_at := k.updated_at,
            tool_name := k.tool_name,
            tool_version := k.tool_version,
            symptom := k.symptom,
            apply_condition := k.apply_condition,
            remedy_candidates := k.remedy_candidates,
            evidence_type := k.evidence_type,
            verified := false,
            verification_status := 'unverified'
        ) order by k.published_at desc nulls last, k.entry_id)
        from {{ ref('stg_public__knowledge') }} k
        where k.kind in ('remedy', 'tool_release')
          and (
              list_contains(coalesce(k.error_codes, cast([] as varchar[])), coalesce(nullif(l.error_code, ''), l.canonical_code, ''))
              or (nullif(trim(coalesce(k.stage, '')), '') is not null and l.stage = k.stage)
              or exists (
                  select 1 from unnest(coalesce(k.keywords, cast([] as varchar[]))) as kw(term)
                  where strpos(lower(coalesce(l.symptom, '')), lower(kw.term)) > 0
              )
          )
    ), cast([] as struct(
        entry_id varchar, source_url varchar, source_title varchar,
        published_at varchar, updated_at varchar, tool_name varchar, tool_version varchar,
        symptom varchar, apply_condition varchar, remedy_candidates varchar[],
        evidence_type varchar, verified boolean, verification_status varchar
    )[])) as public_remedy_candidates,
    f.cause, f.resolution, f.evidence, f.source as resolution_source, f.resolution_event_id, f.resolved_at,
    case
        when f.occurrence_key = l.occurrence_key then 'resolved'
        when sr.is_retired then 'superseded'
        else 'open'
    end as state
from latest l join summary s using (problem_key)
left join fixes f using (problem_key)
left join selection_retired sr using (problem_key)
