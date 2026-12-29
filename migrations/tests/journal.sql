-- Exercises the same triggers that run during import, saves, restoration and account erasure.
BEGIN;
DO $$
DECLARE
    owner_id uuid:=gen_random_uuid(); outsider uuid:=gen_random_uuid(); page uuid:=gen_random_uuid();
    photo uuid:=gen_random_uuid(); revision uuid:=gen_random_uuid(); doc jsonb; key text:='journal/'||photo||'.png';
BEGIN
    INSERT INTO users(id,email,password_hash,name) VALUES
        (owner_id,owner_id||'@journal.test','unused','One'),(outsider,outsider||'@journal.test','unused','Two');
    INSERT INTO journal_assets(id,user_id,object_key,width,height) VALUES(photo,owner_id,key,300,120);
    doc:=jsonb_build_object('cover_id',photo,'blocks',jsonb_build_array(
        jsonb_build_object('children',jsonb_build_array(jsonb_build_object('asset_id',photo)))));
    INSERT INTO entries(id,user_id,body,document) VALUES(page,owner_id,'Source',doc);
    IF (SELECT count(*) FROM journal_asset_refs WHERE asset_id=photo)<>1 THEN
        RAISE EXCEPTION 'duplicate cover and block should use one reference';
    END IF;
    BEGIN
        INSERT INTO entries(id,user_id,body,document) VALUES(gen_random_uuid(),outsider,'Unrelated',doc);
        RAISE EXCEPTION 'cross-account image accepted';
    EXCEPTION WHEN foreign_key_violation THEN NULL;
    END;
    BEGIN
        INSERT INTO journal_links(user_id,source_id,target_id) VALUES(outsider,page,page);
        RAISE EXCEPTION 'cross-account link accepted';
    EXCEPTION WHEN foreign_key_violation THEN NULL;
    END;
    INSERT INTO journal_revisions(id,user_id,entry_id,document,tags,version,favorite,locked)
        VALUES(revision,owner_id,page,doc-'cover_id','{}',1,false,false);
    UPDATE entries SET document='{}',version=2 WHERE id=page;
    IF NOT EXISTS(SELECT FROM journal_asset_refs WHERE revision_id=revision AND asset_id=photo)
       OR EXISTS(SELECT FROM journal_assets WHERE id=photo AND orphaned_at IS NOT NULL) THEN
        RAISE EXCEPTION 'lost image retained by history';
    END IF;
    DELETE FROM entries WHERE id=page;
    IF NOT EXISTS(SELECT FROM journal_assets WHERE id=photo AND orphaned_at IS NOT NULL) THEN
        RAISE EXCEPTION 'unreferenced image has no pending cleanup';
    END IF;
    DELETE FROM users WHERE id=owner_id;
    IF NOT EXISTS(SELECT FROM outbox WHERE template='delete_journal_asset' AND payload->>'key'=key) THEN
        RAISE EXCEPTION 'missing durable storage deletion';
    END IF;
END $$;
ROLLBACK;
