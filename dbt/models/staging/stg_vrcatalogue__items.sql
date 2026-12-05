{# VRCatalogue Open Data, CC BY 4.0, 2026-10-31.
   https://huggingface.co/datasets/vrcatalogue/vrcatalogue-open-data/tree/11b210d032985195b43ada47d728df3c3d97a21c/data #}
{% if env_var('KAIHEN_VRCATALOGUE_READY', '0') == '1' %}
{% set root = env_var('KAIHEN_VRCATALOGUE_ROOT') | replace("'", "''") %}
with roles as (
    select cast(booth_item_id as varchar) as product_id, 'avatar' as role
    from read_parquet('{{ root }}/avatars.parquet')
    where booth_item_id is not null
    union all
    select cast(i.item_id as varchar), c.slug
    from read_parquet('{{ root }}/item_categories.parquet') i
    join read_parquet('{{ root }}/categories.parquet') c using (category_id)
    where i.is_primary and c.slug in ('clothing', 'hair')
)
select product_id, case when count(distinct role) = 1 then min(role) end as role
from roles group by product_id
{% else %}
select cast(null as varchar) as product_id, cast(null as varchar) as role where false
{% endif %}
