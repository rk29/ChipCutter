@cad @measurement
Feature: Imperial STEP Unit Conversion and Planar Face Measurement
  As a CNC Machinist
  I want imperial inch STEP models to convert into canonical millimeters and the measurement tool to report exact parallel face gaps and dihedral angles
  So that I can import inch CAD parts and inspect planar feature depths and bevel angles reliably

  Scenario: Importing an imperial inch STEP model converts part bounds into millimeters
    Given a variable "w_in" with an arbitrary value between 1.5 and 4.5
    And a variable "d_in" with an arbitrary value between 1 and 3.5 that is not equal to $w_in
    And a variable "h_in" with an arbitrary value between 0.375 and 1.25 that is not equal to $d_in
    And an imperial inch STEP model of size $w_in by $d_in by $h_in inches
    When I import the step-model
    Then the imported imperial STEP model has bounding dimensions $(w_in * 25.4) by $(d_in * 25.4) by $(h_in * 25.4) mm within geometric tolerance

  Scenario: Measuring two parallel planar faces reports their exact parallel gap within measurement tolerance
    Given an imported STEP model containing parallel planar faces separated by a generated gap
    When I measure the target CAD geometry with the measurement tool
    Then the measurement tool reports the exact generated parallel-face-gap within tolerance

  Scenario: Measuring two angled planar faces reports their dihedral angle within measurement tolerance
    Given two planar faces meeting at a generated acute angle
    When I measure the target CAD geometry with the measurement tool
    Then the measurement tool reports the exact generated dihedral-angle within tolerance
