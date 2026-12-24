{{ config(materialized='table') }}

{# Owned avatars with no profile in the checked sources, ranked by owned and public demand signals.
   Only rows whose every source was read (all_sources_ready) are candidates; a null wish count means
   the demand source was not read, not zero. #}
select
    row_number() over (order by outfit_tag_item_count desc, coalesce(wish_lists_count, -1) desc, avatar_name) as candidate_rank,
    booth_item_id,
    avatar_name,
    shop_name,
    published_at,
    wish_lists_count,
    outfit_tag_item_count,
    evidence_status,
    checked_sources,
    source_status
from {{ ref('mart_owned_avatar_profile_status') }}
where is_uncreated_candidate
order by candidate_rank
