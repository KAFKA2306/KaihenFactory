{# VRCatalogue Open Data, CC BY 4.0, 2026-10-31.
   https://huggingface.co/datasets/vrcatalogue/vrcatalogue-open-data #}
{% if env_var('KAIHEN_COMPATIBILITY_READY', '0') == '1' %}
{% set root = env_var('KAIHEN_VRCATALOGUE_ROOT') | replace("'", "''") %}
select distinct cast(c.item_id as varchar) as product_id,
    cast(a.booth_item_id as varchar) as avatar_product_id
from read_parquet('{{ root }}/item_avatar_compatibility.parquet') c
join read_parquet('{{ root }}/avatars.parquet') a using (avatar_id)
where c.verified is true and a.booth_item_id is not null
{% else %}
select cast(null as varchar) as product_id, cast(null as varchar) as avatar_product_id where false
{% endif %}
