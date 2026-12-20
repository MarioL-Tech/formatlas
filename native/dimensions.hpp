#pragma once

#include "step_assembly.hpp"

#include <gp_Pnt.hxx>

struct ModelFrame {
    gp_Pnt center;
    double units_per_normalized;
};

void measure_shape(const TopoDS_Shape& shape, const ModelFrame& frame,
                   const std::vector<Component>& components);
