with filter_keys(category) as (
    select * from (values
        ('candidates'), ('avatar'), ('clothing'), ('hair'),
        ('accessory'), ('item'), ('wait'), ('unknown'), ('tool'), ('excluded')
    ) as filters(category)
),
product_filters as (
    select 'product_filter' as metric, f.category,
        count(p.product_key) filter (where
            (f.category = 'candidates' and (p.can_select_avatar or p.can_add_item))
            or (f.category = 'wait' and p.selection_action != 'none' and not p.can_select_avatar and not p.can_add_item)
            or (f.category in ('avatar', 'clothing', 'hair', 'accessory', 'item') and p.selection_role = f.category and (p.can_select_avatar or p.can_add_item))
            or (f.category in ('unknown', 'tool', 'excluded') and p.selection_role = f.category)
        ) as count
    from filter_keys f
    left join {{ ref('mart_products') }} p on true
    group by f.category
),
upload_progress as (
    select 'upload_progress' as metric, progress_label as category, count(*) as count
    from {{ ref('mart_uploads') }}
    group by progress_label
),
upload_groups as (
    select 'upload_group' as metric, groups.category,
        count(u.selection_id) filter (where
            (groups.category = 'pending' and u.state = 'pending')
            or (groups.category = 'attention' and u.state in ('stopped', 'compatibility_unconfirmed', 'output_missing', 'upload_review_required'))
            or (groups.category = 'cau_registered' and u.state = 'cau_registered')
            or (groups.category = 'confirmed' and u.state in ('upload_confirmed_cau', 'upload_confirmed_manual'))
            or (groups.category = 'tryon_rendered' and u.has_complete_previews and u.state not in ('cancelled', 'dismissed'))
        ) as count
    from (values ('pending'), ('attention'), ('cau_registered'), ('confirmed'), ('tryon_rendered')) as groups(category)
    left join {{ ref('mart_uploads') }} u on true
    group by groups.category
),
issue_groups as (
    select 'issue_state' as metric, states.category,
        count(i.issue_id) filter (where i.state = states.category) as count
    from (values ('open'), ('resolved'), ('superseded')) as states(category)
    left join {{ ref('mart_issues') }} i on true
    group by states.category
),
issue_kinds as (
    select 'issue_kind' as metric, kinds.category,
        count(i.issue_id) filter (where i.state = 'open' and
            ((kinds.category = 'warning' and i.event_type = 'warning')
             or (kinds.category = 'actionable' and i.event_type != 'warning'))
        ) as count
    from (values ('warning'), ('actionable')) as kinds(category)
    left join {{ ref('mart_issues') }} i on true
    group by kinds.category
),
readiness as (
    select 'product_readiness' as metric, readiness.category,
        count(p.product_key) filter (where
            (readiness.category = 'selectable' and (p.can_select_avatar or p.can_add_item))
            or (readiness.category = 'package_or_prefab_wait' and p.selection_action != 'none' and not p.can_select_avatar and not p.can_add_item)
        ) as count
    from (values ('selectable'), ('package_or_prefab_wait')) as readiness(category)
    left join {{ ref('mart_products') }} p on true
    group by readiness.category
),
combination_tiers as (
    select 'combination_tier' as metric, tiers.category,
        count(distinct c.avatar_product_key || '::' || c.item_product_key) filter (
            where c.compatibility_tier = tiers.category
        ) as count
    from (values ('confirmed'), ('listed'), ('convertible')) as tiers(category)
    left join {{ ref('mart_combinations') }} c on true
    group by tiers.category
)
select * from product_filters
union all select * from upload_progress
union all select * from upload_groups
union all select * from issue_groups
union all select * from issue_kinds
union all select * from readiness
union all select * from combination_tiers
