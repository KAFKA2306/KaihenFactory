{% macro vault_table_cell(value) -%}
    replace({{ markdown_label("coalesce(nullif((" ~ value ~ ")::varchar, ''), '-')") }}, '|', '&#124;')
{%- endmacro %}

{% macro vault_code_span(value) -%}
    '`' || replace(regexp_replace(coalesce(({{ value }})::varchar, ''), '[[:cntrl:]]', ' ', 'g'), '`', '''') || '`'
{%- endmacro %}

{% macro vault_scrub_ids(value) -%}
    regexp_replace(coalesce(({{ value }})::varchar, ''), '(avtr|usr)_[A-Za-z0-9-]+', 'REDACTED', 'g')
{%- endmacro %}

{% macro vault_yaml_str(value) -%}
    '''' || replace(regexp_replace(coalesce(({{ value }})::varchar, ''), '[[:cntrl:]]', ' ', 'g'), '''', '''''') || ''''
{%- endmacro %}

{% macro vault_norm_epoch_ms(ts_expr) -%}
    case
        when ({{ ts_expr }}) is null or ({{ ts_expr }})::bigint <= 0 then null
        when ({{ ts_expr }})::bigint > 100000000000000 then (({{ ts_expr }})::bigint // 1000000)
        when ({{ ts_expr }})::bigint > 100000000000 then ({{ ts_expr }})::bigint
        else (({{ ts_expr }})::bigint * 1000)
    end
{%- endmacro %}

{% macro vault_jst_datetime(ms_expr) -%}
    case
        when ({{ ms_expr }}) is not null and ({{ ms_expr }})::bigint > 0 then
            strftime((epoch_ms(({{ ms_expr }})::bigint) AT TIME ZONE 'UTC') + interval '9 hours', '%Y-%m-%d %H:%M JST')
        else '-'
    end
{%- endmacro %}

{% macro vault_jst_date(ms_expr) -%}
    case
        when ({{ ms_expr }}) is not null and ({{ ms_expr }})::bigint > 0 then
            strftime((epoch_ms(({{ ms_expr }})::bigint) AT TIME ZONE 'UTC') + interval '9 hours', '%Y-%m-%d')
        else null
    end
{%- endmacro %}

{% macro vault_utc_rfc3339(ms_expr) -%}
    case
        when ({{ ms_expr }}) is not null and ({{ ms_expr }})::bigint > 0 then
            strftime((epoch_ms(({{ ms_expr }})::bigint) AT TIME ZONE 'UTC'), '%Y-%m-%dT%H:%M:%SZ')
        else null
    end
{%- endmacro %}

{% macro vault_booth_link(product_id_expr) -%}
    case
        when regexp_matches(coalesce(({{ product_id_expr }})::varchar, ''), '^[0-9]+$') then
            '[BOOTH](https://booth.pm/ja/items/' || ({{ product_id_expr }})::varchar || ')'
        else '-'
    end
{%- endmacro %}
