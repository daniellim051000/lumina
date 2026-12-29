use lumina_contracts::*;
use schemars::generate::SchemaSettings;
use serde_json::{Value, json};

fn main() {
    let mut generator = SchemaSettings::openapi3().into_generator();
    let mut doc = json!({
        "openapi":"3.0.3",
        "info":{"title":"Lumina","version":"1.0.0"},
        "servers":[{"url":"http://localhost:5150/api/v1"}],
        "components":{"securitySchemes":{
            "device":{"type":"http","scheme":"bearer"},
            "session":{"type":"apiKey","in":"cookie","name":"lumina_session"}
        }},
        "security":[{"device":[]},{"session":[]}],
        "paths":{}
    });
    macro_rules! routes {
        ($( $name:ident $method:ident $path:literal $input:ty => $output:ty; )*) => {$({
            let response=generator.subschema_for::<$output>();
            let problem=generator.subschema_for::<Problem>();
            let mut op=json!({"operationId":stringify!($name),"responses":{
                "200":{"description":"Success","content":{"application/json":{"schema":response}}},
                "default":{"description":"Request failed","content":{"application/json":{"schema":problem}}}
            }});
            let mut params = Vec::new();
            for p in $path.split('/').filter(|s|s.starts_with('{')) {
                params.push(json!({"name":p.trim_matches(['{','}']),"in":"path","required":true,"schema":{"type":"string"}}));
            }
            if matches!(stringify!($name), "listTasks"|"listEntries"|"focusHistory") {
                params.push(json!({"name":"cursor","in":"query","schema":{"type":"string"}}));
            }
            if matches!(stringify!($name), "listEntries"|"listTasks") {
                params.push(json!({"name":"q","in":"query","schema":{"type":"string"}}));
            }
            if stringify!($method)=="delete" && matches!($path,"/tasks/{id}"|"/journal/{id}"|"/projects/{id}") {
                params.push(json!({"name":"version","in":"query","required":true,"schema":{"type":"integer","format":"int64"}}));
            }
            if $path.starts_with("/auth/") && $path!="/auth/logout" { op["security"]=json!([]); }
            if !params.is_empty() { op["parameters"]=json!(params); }
            if stringify!($input)!="()" {
                let req=generator.subschema_for::<$input>();
                op["requestBody"]=json!({"required":true,"content":{"application/json":{"schema":req}}});
            }
            doc["paths"][$path][stringify!($method)]=op;
        })*}
    }
    routes! {
        register post "/auth/register" Registration => OkResult;
        verify post "/auth/verify" Code => OkResult;
        login post "/auth/login" Credentials => Login;
        deviceLogin post "/auth/device" Credentials => Login;
        logout post "/auth/logout" () => OkResult;
        forgot post "/auth/forgot" EmailInput => OkResult;
        reset post "/auth/reset" Reset => OkResult;
        profile get "/me" () => Profile;
        updateProfile put "/me" Preferences => Profile;
        updatePassword post "/me/password" PasswordChange => OkResult;
        changeEmail post "/me/email" Credentials => OkResult;
        devices get "/me/devices" () => Devices;
        revokeDevice delete "/me/devices/{id}" () => OkResult;
        closeAccount post "/me/delete" Confirm => OkResult;
        feedback post "/feedback" FeedbackInput => IdResult;
        listProjects get "/projects" () => Projects;
        addProject post "/projects" ProjectInput => Project;
        editProject put "/projects/{id}" ProjectInput => Project;
        deleteProject delete "/projects/{id}" () => OkResult;
        invite post "/projects/{id}/invitations" EmailInput => Invitation;
        listInvites get "/invitations" () => Invitations;
        acceptInvite post "/invitations/accept" Code => Project;
        revokeInvite delete "/invitations/{id}" () => OkResult;
        removeMember delete "/projects/{id}/members/{member}" () => OkResult;
        transfer post "/projects/{id}/transfer" MemberInput => Project;
        listTasks get "/tasks" () => Tasks;
        addTask post "/tasks" TaskInput => Task;
        editTask put "/tasks/{id}" TaskInput => Task;
        deleteTask delete "/tasks/{id}" () => OkResult;
        bulkTasks post "/tasks/bulk" BulkTasks => OkResult;
        comments get "/tasks/{id}/comments" () => Comments;
        addComment post "/tasks/{id}/comments" TextInput => Comment;
        focus get "/focus" () => Focus;
        startFocus post "/focus" FocusStart => Focus;
        controlFocus post "/focus/{id}/action" FocusAction => Focus;
        savePresets put "/focus/settings" FocusSettings => Focus;
        focusHistory get "/focus/history" () => FocusHistory;
        listEntries get "/journal" () => Entries;
        addEntry post "/journal" EntryInput => Entry;
        editEntry put "/journal/{id}" EntryInput => Entry;
        deleteEntry delete "/journal/{id}" () => OkResult;
        setMood put "/mood" Mood => Mood;
        insights get "/insights" () => Insights;
    }
    doc["paths"]["/events"]["get"] = json!({"operationId":"updates",
        "responses":{"200":{"description":"Invalidation events","content":{"text/event-stream":{"schema":{"type":"string","format":"binary"}}}}}});
    doc["paths"]["/me/avatar"]["put"] = json!({
        "operationId":"uploadAvatar","requestBody":{"required":true,"content":{
            "image/jpeg":{"schema":{"type":"string","format":"binary"}},
            "image/png":{"schema":{"type":"string","format":"binary"}}}},
        "responses":{"200":{"description":"Updated profile","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Profile"}}}}}});
    doc["paths"]["/avatars/{id}"]["get"] = json!({
        "operationId":"avatar","parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"string"}}],
        "responses":{"200":{"description":"Profile picture","content":{"application/octet-stream":{"schema":{"type":"string","format":"binary"}}}}}});
    doc["paths"]["/me/export"]["get"] = json!({
        "operationId":"exportData","responses":{"200":{"description":"Private JSON export","content":{"application/octet-stream":{"schema":{"type":"string","format":"binary"}}}}}});
    for item in doc["paths"].as_object_mut().unwrap().values_mut() {
        for method in ["put", "post", "delete"] {
            if let Some(op) = item.get_mut(method) {
                let headers = op
                    .as_object_mut()
                    .unwrap()
                    .entry("parameters")
                    .or_insert_with(|| json!([]));
                headers.as_array_mut().unwrap().push(json!({"name":"X-Lumina","in":"header","required":true,"schema":{"type":"string","default":"1"}}));
            }
        }
    }
    doc["components"]["schemas"] = Value::Object(generator.take_definitions(false));
    println!("{}", serde_json::to_string_pretty(&doc).unwrap());
}
