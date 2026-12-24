{{ config(materialized='view') }}

{# Search cards that look like a MochiFitter profile for the given avatar term.
   Titles are truncated by BOOTH, so the term is checked as a substring of the card title. #}
select distinct
    s.search_term,
    s.booth_item_id,
    s.title_truncated,
    s.shop_brand,
    s.price_jpy_text,
    s.source_url,
    s.retrieved_on
from {{ ref('stg_booth__profile_search') }} s
where regexp_matches(s.title_truncated, 'もちふぃった|MochiFitter|Mochifitter|変換プロファイル|Conversion Profile')
  and strpos(lower(s.title_truncated), lower(s.search_term)) > 0
