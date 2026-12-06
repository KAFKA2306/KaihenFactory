with events as (
    select distinct *, coalesce(try_cast(occurred_at as timestamptz),
        to_timestamp(occurred_at_epoch_ms / 1000.0)) as event_at
    from {{ ref('stg_local__events') }}
), observed as (
    select *,
        sha256(to_json(struct_pack(kind := event_type, scope := selection_id,
            stage := stage, target := target_guid, platform := platform,
            signature := coalesce(nullif(error_code, ''), symptom)))) as problem_key,
        coalesce(attempt_id, event_id) as occurrence_key
    from events where event_type in ('error', 'crash', 'issue', 'warning')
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
    from events r join observed o on r.issue_id = o.problem_key and r.occurrence_event_id = o.event_id
    where r.event_type = 'resolution' and r.resolution_result = 'success'
      and nullif(trim(r.resolution), '') is not null
      and nullif(trim(r.evidence), '') is not null
      and nullif(trim(r.source), '') is not null
      and r.event_at >= o.event_at
    qualify row_number() over (
        partition by o.problem_key order by o.event_at desc nulls last, r.event_at desc, r.event_id desc
    ) = 1
)
select l.problem_key as issue_id, l.event_type, l.selection_id, l.stage, l.target_guid, l.platform,
    l.symptom, l.error_code, s.occurrences, s.first_seen, s.last_seen, l.event_id as last_event_id,
    l.request_hash, l.missing_guids,
    case
        when l.event_type = 'warning' and l.error_code = 'missing_non_script_dependency_guids'
            then '旧SDK・非スクリプト依存の欠損を警告して取り込みました'
        when l.event_type = 'warning' and l.error_code = 'existing_yaml_asset_reused'
            then '同一GUID・パス・Importerの既存YAMLアセットを保持して再利用しました'
        when l.error_code = 'missing_script_dependency_guids'
            then 'Prefabのスクリプト依存が見つかりません'
        when l.error_code = 'missing_dependency_guids'
            or strpos(lower(coalesce(l.symptom, '')), 'missing dependency guid') > 0
            then 'Prefabの依存アセットが見つかりません'
        when strpos(lower(coalesce(l.symptom, '')), 'close unity editor first') > 0
            then 'Unity Editorを閉じてから実行してください'
        when strpos(lower(coalesce(l.symptom, '')), 'no valid unity editor license') > 0
            or strpos(lower(coalesce(l.symptom, '')), 'license is not active') > 0
            then 'Unityライセンスが未認証です（Unity Hubで認証してください）'
        when strpos(lower(coalesce(l.symptom, '')), 'guid already exists at a different path') > 0
            then '同一GUIDの別アセットが既にUnityに存在します'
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
    f.cause, f.resolution, f.evidence, f.source as resolution_source, f.resolution_event_id, f.resolved_at,
    case when f.occurrence_key = l.occurrence_key then 'resolved' else 'open' end as state
from latest l join summary s using (problem_key) left join fixes f using (problem_key)
