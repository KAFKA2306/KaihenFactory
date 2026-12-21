{{ config(materialized='view') }}

{# Public BOOTH price/free metadata only. Missing or failed price metadata is
   kept as cost_class='unknown'; it is never coerced to 0 / 'free'. #}
with public_price_rows as (
    select
        cast(product_id as varchar) as product_id,
        cast(price as bigint) as price_jpy,
        case
            when price is null then 'unknown'
            when price = 0 then 'free'
            when price > 0 then 'paid'
            else 'unknown'
        end as cost_class,
        nullif(trim(booth_url), '') as booth_url,
        'boothitemmanager_free_catalog' as source_name
    from {{ ref('stg_booth__free_candidates') }}
    where regexp_full_match(coalesce(cast(product_id as varchar), ''), '[0-9]+')
),
known_public_products as (
    select distinct cast(product_id as varchar) as product_id
    from {{ ref('stg_booth__products') }}
    where regexp_full_match(coalesce(cast(product_id as varchar), ''), '[0-9]+')
),
combined as (
    select product_id, price_jpy, cost_class, booth_url, source_name
    from public_price_rows
    union all
    select
        k.product_id,
        cast(null as bigint) as price_jpy,
        'unknown' as cost_class,
        'https://booth.pm/ja/items/' || k.product_id as booth_url,
        'booth_public_product_metadata' as source_name
    from known_public_products k
    where not exists (
        select 1 from public_price_rows p where p.product_id = k.product_id
    )
),
ranked as (
    select
        product_id,
        price_jpy,
        cost_class,
        booth_url,
        source_name,
        timestamp '2026-10-31 00:00:00' as observed_at
    from combined
    qualify row_number() over (
        partition by product_id
        order by
            case cost_class when 'free' then 0 when 'paid' then 1 else 2 end,
            coalesce(booth_url, ''),
            source_name
    ) = 1
)
select product_id, price_jpy, cost_class, booth_url, source_name, observed_at
from ranked
