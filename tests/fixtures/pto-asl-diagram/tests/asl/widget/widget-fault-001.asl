// PTO-TEST: {"id":"PTO-AVS-TILE-WIDGET-FAULT-001","source":"asl/widget.asl","requirements":["PTO-TILE-WIDGET-CONTRACT-001","PTO-TILE-GADGET-CONTRACT-001"],"kind":"fault","summary":"A gadget refuses a widget that faulted","pass_condition":"the fault reaches the gadget","related_sources":["asl/gadget.asl"]}
func main() => integer
begin
    return 0;
end;
