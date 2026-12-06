{# One row per outfit/avatar product pair from the pinned public listing dataset.
   `verified` in the source means the pair was confirmed against the product listing;
   it does not mean the outfit was tested in Unity or endorsed by BOOTH. #}
select distinct
    cast(product_id as varchar) as outfit_product_id,
    cast(avatar_product_id as varchar) as avatar_product_id,
    'product_pair' as relation_scope,
    'verified_listing_match' as evidence_type,
    'vrcatalogue_open_data' as evidence_source,
    'https://huggingface.co/datasets/vrcatalogue/vrcatalogue-open-data/blob/11b210d032985195b43ada47d728df3c3d97a21c/data/item_avatar_compatibility.parquet' as source_record_url,
    '11b210d032985195b43ada47d728df3c3d97a21c' as source_revision,
    'https://booth.pm/ja/items/' || cast(product_id as varchar) as outfit_listing_url,
    'https://booth.pm/ja/items/' || cast(avatar_product_id as varchar) as avatar_listing_url
from {{ ref('stg_vrcatalogue__compatibility') }}
