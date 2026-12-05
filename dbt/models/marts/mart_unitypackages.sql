select p.product_key, p.package_path, p.sha256, p.source, p.prefabs, p.inspection_error
from {{ ref('stg_booth__packages') }} p
join {{ ref('mart_products') }} product using (product_key)
