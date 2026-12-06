{# VRCatalogue Open Data avatar metadata for deterministic name/slug matching #}
{% if env_var('KAIHEN_VRCATALOGUE_READY', '0') == '1' %}
{% set root = env_var('KAIHEN_VRCATALOGUE_ROOT') | replace("'", "''") %}
select
    cast(booth_item_id as varchar) as product_id,
    lower(coalesce(slug, '')) as slug,
    coalesce(name_en, '') as name_en,
    coalesce(name_ja, '') as name_ja
from read_parquet('{{ root }}/avatars.parquet')
where booth_item_id is not null
{% else %}
select
    cast(null as varchar) as product_id,
    cast(null as varchar) as slug,
    cast(null as varchar) as name_en,
    cast(null as varchar) as name_ja
where false
{% endif %}
