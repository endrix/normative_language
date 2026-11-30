// PTO-UNIT: {"id":"PTO-TEST-TILE-WIDGET-UNIT-001","surface":"tile","classification":["widget","WIDGET","widget-unit-001"],"depends_on":["PTO-TILE-WIDGET","PTO-TILE-WIDGET-CONTRACT-001"]}
// PTO-TEST: {"id":"PTO-AVS-TILE-WIDGET-UNIT-001","source":"asl/widget.asl","requirements":[],"kind":"boundary","summary":"The widget unit elaborates","pass_condition":"the unit elaborates without a fault","related_sources":["asl/widget.asl"]}
func main() => integer
begin
    return 0;
end;
