-- Read text runs in document order. Formatting a word must not split it
-- into separate searchable terms or add Markdown syntax to an excerpt.
CREATE FUNCTION journal_text(doc jsonb) RETURNS text
LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT coalesce(string_agg(
        (SELECT string_agg(span->>'text','' ORDER BY pos)
         FROM jsonb_array_elements(content) WITH ORDINALITY AS runs(span,pos)),
        ' ' ORDER BY block_pos
    ),'')
    FROM jsonb_path_query(doc,'strict $.** ? (exists(@.content)).content')
        WITH ORDINALITY AS blocks(content,block_pos)
$$;

-- Keep cheap timeline reads independent of the size of the JSON document.
-- The preview is derived and cannot go stale or be set by a caller.
ALTER TABLE entries ADD COLUMN journal_preview text[] GENERATED ALWAYS AS (
    ARRAY[coalesce(document->>'title',''),document->>'icon',
          left(coalesce(journal_text(document),body),200)]
) STORED;
