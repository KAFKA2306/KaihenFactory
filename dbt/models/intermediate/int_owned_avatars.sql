{{ config(materialized='view') }}

{# Owned 3D characters (BOOTH category 3Dキャラクター, id 208) with the search term and the
   community-sheet keys they correspond to. Keys come only from the explicit alias list below;
   a key derived from the title would match unrelated sheet rows. One owned item can cover several
   avatars (e.g. a body bundled with several names), so keys are a list. #}
with owned as (
    select
        booth_item_id,
        name,
        shop_subdomain,
        shop_name,
        published_at,
        tags,
        -- Same rule as owned_avatar_sources.search_term_for_title: text inside 「」 or 『』; otherwise the
        -- title without 【…】 and " / " suffix, reduced to its last whitespace-separated token.
        case
            when regexp_matches(name, '[「『][^」』]+[」』]')
                then trim(regexp_extract(name, '[「『]([^」』]+)[」』]', 1))
            else regexp_extract(
                trim(split_part(regexp_replace(name, '【[^】]*】', ' ', 'g'), ' / ', 1)),
                '([^ ]+)$', 1)
        end as search_term
    from {{ ref('stg_booth_library__items') }}
    where sub_category_id = 208
)
select
    o.booth_item_id,
    o.name,
    o.shop_subdomain,
    o.shop_name,
    o.published_at,
    o.tags,
    o.search_term,
    list_distinct(list_filter(
        [
            case when o.name like '%INABA%' then 'inaba' end,
            case when o.name like '%椎名%' then 'shiina' end,
            case when o.name like '%狐雨%' then 'kosame' end,
            case when o.name like '%ハオラン%' then 'haolan' end,
            case when o.name like '%セレスティア%' then 'selestia' end,
            case when o.name like '%ミルティナ%' then 'milltina' end,
            case when o.name like '%ルルネ%' then 'rurune' end,
            case when o.name like '%ポチ%' then 'pochi' end,
            case when o.name like '%NecoMaid%' then 'newnecomaid' end,
            case when o.name like '%早川葵%' then 'hayakawaaoi' end,
            case when o.name like '%ユリウス%' then 'julius' end,
            case when o.name like '%RadDoll%' then 'raddollv3' end,
            case when o.name like '%Julius%' then 'julius' end
        ],
        lambda k: k is not null
    )) as avatar_keys
from owned o
