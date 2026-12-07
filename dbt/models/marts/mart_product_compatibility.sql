{# One row per outfit/avatar product pair from the pinned public listing dataset.
   `verified` in the source means the pair was confirmed against the product listing;
   it does not mean the outfit was tested in Unity or endorsed by BOOTH. #}
select distinct
    outfit_product_id,
    avatar_product_id,
    relation_scope,
    evidence_type,
    evidence_source,
    source_record_url,
    source_revision,
    outfit_listing_url,
    avatar_listing_url
from (
    select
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
    union all
    select
        outfit_product_id,
        avatar_product_id,
        'product_pair' as relation_scope,
        case when coalesce(evidence_type, '') in ('verified_listing_match', 'prior_upload_verified')
             then 'public_knowledge_note'
             else coalesce(nullif(evidence_type, ''), 'public_knowledge_note') end as evidence_type,
        'public_knowledge' as evidence_source,
        source_url as source_record_url,
        coalesce(updated_at, published_at, 'unverified_public_note') as source_revision,
        'https://booth.pm/ja/items/' || outfit_product_id as outfit_listing_url,
        'https://booth.pm/ja/items/' || avatar_product_id as avatar_listing_url
    from {{ ref('stg_public__knowledge') }}
    where kind = 'product_compatibility'
      and regexp_full_match(coalesce(outfit_product_id, ''), '[0-9]+')
      and regexp_full_match(coalesce(avatar_product_id, ''), '[0-9]+')
) paired
