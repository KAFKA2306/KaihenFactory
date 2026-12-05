{% macro markdown_label(value) -%}
    {%- set escaped = [['&', '&amp;'], ['<', '&lt;'], ['>', '&gt;'], ['[', '&#91;'], [']', '&#93;'], ['*', '&#42;'], ['_', '&#95;'], ['`', '&#96;']] -%}
    {%- for pair in escaped -%}replace({%- endfor -%}
    replace(regexp_replace({{ value }}, '[[:cntrl:]]', ' ', 'g'), chr(92), ' ')
    {%- for pair in escaped -%}, '{{ pair[0] }}', '{{ pair[1] }}'){%- endfor -%}
{%- endmacro %}
