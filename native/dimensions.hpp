#pragma once

#include <gp_Pnt.hxx>

class TopoDS_Shape;

struct ModelFrame {
    gp_Pnt center;
    double units_per_normalized;
};

void measure_shape(const TopoDS_Shape& shape, const ModelFrame& frame);
