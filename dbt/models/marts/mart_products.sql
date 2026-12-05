with dictionary_roles as (
    select product_id, list(role order by role) as roles,
           case when count(*) = 1 then min(role) end as role
    from {{ ref('stg_vrcatalogue__items') }} group by product_id
), listed_compatibility as (
    select product_id, list(avatar_product_id order by avatar_product_id) as avatar_product_ids
    from {{ ref('stg_vrcatalogue__compatibility') }}
    where product_id in (select product_id from {{ ref('stg_booth__products') }})
    group by product_id
), mochi_profiles as (
    select product_id, list(struct_pack(profile_id := profile_id, download_url := download_url,
        forward_support := forward_support, reverse_support := reverse_support,
        profile_version := profile_version) order by profile_id) as profiles
    from {{ ref('stg_mochifitter__profiles') }}
    group by product_id
), successful as (
    select r.*
    from {{ ref('stg_local__requests') }} r
    join {{ ref('mart_uploads') }} u using (selection_id)
    where r.decision = 'accepted' and u.platform = 'windows'
      and u.state in ('upload_confirmed_manual', 'upload_confirmed_cau')
), packages as (
    select p.product_key, pkg.source as source, pkg.sha256 as sha256,
        pkg.prefabs as prefabs, pkg.inspection_error as inspection_error
    from {{ ref('stg_booth__products') }} p, unnest(p.packages) as t(pkg)
), current_prefabs as (
    select distinct p.product_key, p.source, p.sha256, prefab.guid
    from packages p, unnest(p.prefabs) as t(prefab)
    where p.inspection_error is null
), latest_request as (
    select r.*
    from {{ ref('stg_local__requests') }} r
    where r.decision = 'accepted' and r.saved_at_ns is not null and r.is_current
    qualify rank() over (order by r.saved_at_ns desc) = 1
), last_avatar as (
    select p.product_key, struct_pack(guid := p.guid, source := p.source, sha256 := p.sha256) as binding
    from latest_request r
    join current_prefabs p on p.product_key = r.avatar_product_key and p.guid = r.avatar_prefab_guid
        and p.source = r.avatar_package.source and p.sha256 = r.avatar_package.sha256
    where (select count(*) from latest_request) = 1
), unique_prefabs as (
    select candidate.product_key,
        first(struct_pack(guid := candidate.guid, source := candidate.source, sha256 := candidate.sha256)) as binding
    from current_prefabs as candidate
    where not exists (select 1 from packages bad
        where bad.product_key = candidate.product_key and bad.inspection_error is not null)
    group by candidate.product_key having count(*) = 1
), requested_items as (
    select r.selection_id, unnest(r.items) as item
    from successful r
), matched_selections as (
    select i.selection_id
    from requested_items i
    left join current_prefabs p on p.product_key = i.item.product_key
        and p.guid = i.item.prefab_guid
        and p.source = i.item.package.source and p.sha256 = i.item.package.sha256
    group by i.selection_id
    having count(*) = count(p.guid)
), current_combinations as (
    select distinct r.avatar_product_key, r.avatar_prefab_guid, r.avatar_package, r.items
    from successful r
    join matched_selections m on m.selection_id = r.selection_id
    join current_prefabs a on a.product_key = r.avatar_product_key and a.guid = r.avatar_prefab_guid
        and a.source = r.avatar_package.source and a.sha256 = r.avatar_package.sha256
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
    join current_prefabs p
      on p.product_key = b.product_key and p.source = b.package.source
      and p.sha256 = b.package.sha256 and p.guid = b.guid
), preferred as (
    select product_key, role, case when count(*) = 1 then first(struct_pack(guid := guid, source := source, sha256 := sha256)) end as binding
    from current_bindings group by product_key, role
)
select p.* exclude (packages), a.binding as previous_avatar, i.binding as previous_item,
       u.binding as single_prefab, c.bindings as known_combinations, recent.binding as last_avatar,
       coalesce(d.roles, []) as dictionary_roles,
       coalesce(l.avatar_product_ids, []) as listed_avatar_product_ids,
       coalesce(mochi.profiles, []) as mochi_profiles,
       case
            when a.binding is not null or recent.binding is not null then 'avatar'
            when i.binding is not null and coalesce(p.product_type, '') not in ('3D衣装','3D髪型','3D靴','3D装飾品','3D衣装・装飾品') then 'item'
            when d.role is not null then d.role
            when p.product_type in ('3Dキャラクター','3D キャラクター') then 'avatar'
            when p.product_type in ('3D衣装','3D靴','3D衣装・装飾品') then 'clothing'
            when p.product_type = '3D髪型' then 'hair'
            when p.product_type = '3D装飾品' then 'accessory'
            when p.product_type in ('3Dツール・システム','ソフトウェア') then 'tool'
            when p.product_type in ('3D環境・ワールド','漫画','小説','音楽一般','技術書','イラスト（その他）','ゲーム関連商品') then 'excluded'
            else 'unknown' end as selection_role,
       coalesce(len(p.packages), 0) as package_count, coalesce(p.packages, []) as packages
from {{ ref('stg_booth__products') }} p
left join dictionary_roles d on d.product_id = p.product_id
left join listed_compatibility l on l.product_id = p.product_id
left join mochi_profiles mochi on mochi.product_id = p.product_id
left join unique_prefabs u on u.product_key = p.product_key
left join last_avatar recent on recent.product_key = p.product_key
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
