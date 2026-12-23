#pragma once

#include <TopoDS_Shape.hxx>

#include <string>
#include <vector>

class STEPControl_Reader;

struct Component {
    int depth;
    std::string name;
    TopoDS_Shape leaf;
    // Transfer-local occurrence ID. Never use a label to resolve a style.
    int step_link = 0;
};

bool check_step_assembly(STEPControl_Reader& reader);
std::vector<Component> step_components(STEPControl_Reader& reader, const TopoDS_Shape& root);
