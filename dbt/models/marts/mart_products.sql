select p.*
from {{ ref('stg_booth__products') }} p
where not (
    starts_with(p.product_key, 'booth:')
    and exists (
        select 1 from {{ ref('stg_booth__products') }} owned
        where starts_with(owned.product_key, 'local:')
          and owned.product_id = p.product_id
          and owned.purchased is true
    )
)
