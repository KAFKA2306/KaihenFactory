with events as (
    select distinct event_id, event_type, attempt_id, selection_id, stage, symptom, occurred_at
    from {{ ref('stg_local__events') }}
    where event_type in ('error', 'crash', 'issue')
)
select sha256(to_json(struct_pack(kind := event_type, scope := selection_id, stage := stage, symptom := symptom))) as issue_id,
       event_type, selection_id, stage, symptom, count(distinct coalesce(attempt_id, event_id)) as occurrences,
       min(occurred_at) as first_seen, max(occurred_at) as last_seen, 'open' as state
from events group by event_type, selection_id, stage, symptom
