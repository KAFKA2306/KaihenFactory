with successful as (
    select r.*
    from {{ ref('stg_local__requests') }} r
    join {{ ref('mart_uploads') }} u using (selection_id)
    where r.decision = 'accepted' and u.platform = 'windows'
      and u.state in ('upload_confirmed_manual', 'upload_confirmed_cau')
), current_prefabs as (
    select p.product_key, p.source, p.sha256, prefab.guid
    from {{ ref('stg_booth__packages') }} p, unnest(p.prefabs) as t(prefab)
    where p.inspection_error is null
), unique_prefabs as (
    select product_key, first(struct_pack(guid := guid, source := source, sha256 := sha256)) as binding
    from (select distinct * from current_prefabs)
    where not exists (select 1 from {{ ref('stg_booth__packages') }} bad
        where bad.product_key = current_prefabs.product_key and bad.inspection_error is not null)
    group by product_key having count(*) = 1
), current_combinations as (
    select distinct r.avatar_product_key, r.avatar_prefab_guid, r.avatar_package, r.items
    from successful r
    join current_prefabs a on a.product_key = r.avatar_product_key and a.guid = r.avatar_prefab_guid
        and a.source = r.avatar_package.source and a.sha256 = r.avatar_package.sha256
    where len(r.items) > 0 and not exists (
        select 1 from unnest(r.items) as t(item)
        where not exists (select 1 from current_prefabs p
            where p.product_key = item.product_key and p.guid = item.prefab_guid
              and p.source = item.package.source and p.sha256 = item.package.sha256)
    )
), combinations as (
    select avatar_product_key,
        list(struct_pack(avatar_prefab_guid := avatar_prefab_guid, avatar_package := avatar_package, items := items)) as bindings
    from current_combinations group by avatar_product_key
), bindings as (
    select avatar_product_key as product_key, avatar_prefab_guid as guid, avatar_package as package, 'avatar' as role
    from successful
    union all
    select item.product_key, item.prefab_guid, item.package, 'item'
    from successful, unnest(items) as t(item)
), current_bindings as (
    select distinct b.product_key, b.role, b.guid, b.package.source as source, b.package.sha256 as sha256
    from bindings b
    join {{ ref('stg_booth__packages') }} p
      on p.product_key = b.product_key and p.source = b.package.source and p.sha256 = b.package.sha256
    cross join unnest(p.prefabs) as t(prefab)
    where p.inspection_error is null and prefab.guid = b.guid
), package_lists as (
    select product_key, count(*) as package_count,
        list(struct_pack(package_path := package_path, source := source, sha256 := sha256,
            prefabs := prefabs, inspection_error := inspection_error) order by source) as packages
    from {{ ref('stg_booth__packages') }}
    group by product_key
), preferred as (
    select product_key, role, case when count(*) = 1 then first(struct_pack(guid := guid, source := source, sha256 := sha256)) end as binding
    from current_bindings group by product_key, role
)
select p.*, a.binding as previous_avatar, i.binding as previous_item,
       u.binding as single_prefab, c.bindings as known_combinations,
       coalesce(pl.package_count, 0) as package_count, pl.packages
from {{ ref('stg_booth__products') }} p
left join package_lists pl on pl.product_key = p.product_key
left join unique_prefabs u on u.product_key = p.product_key
left join combinations c on c.avatar_product_key = p.product_key
left join preferred a on a.product_key = p.product_key and a.role = 'avatar'
left join preferred i on i.product_key = p.product_key and i.role = 'item'
where not (
    starts_with(p.product_key, 'booth:')
    and exists (
        select 1 from {{ ref('stg_booth__products') }} owned
        where starts_with(owned.product_key, 'local:')
          and owned.product_id = p.product_id
          and owned.purchased is true
    )
)
