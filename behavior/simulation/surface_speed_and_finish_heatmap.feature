@simulation @metrology
Feature: Surface Cutting-Speed and Finish-Estimate Heatmap
  As a CNC Machinist
  I want stock simulation to evaluate effective cutting speed, center-tip rubbing, velocity spikes, and estimated surface finish across machined surfaces and display them as viewport heatmaps
  So that I can spot low-speed rubbing zones, dwell marks, and rough finish areas before cutting metal or wood

  Scenario: Ball-nose finishing pass flags low-speed center-tip rubbing zones with quantitative surface speed and finish metrics
    Given a curved-dome 3D model
    And a 3-axis setup with rectangular-box stock
    And a 3d-parallel operation with a ball-nose cutter
    And a model-silhouette boundary with tool-center
    When I generate toolpaths for the setup
    And I enable surface cutting-speed and finish analysis for stock simulation
    And I run setup stock simulation
    Then stock simulation reports finite effective surface speed, rubbing-zone percentage, and estimated surface finish metrics
    And stock simulation flags low-speed center-tip rubbing on shallow surfaces cut near the ball-nose tip

  Scenario: Simultaneous 4th-axis rotary machining evaluates combined linear and rotary surface velocity for spikes and dwell zones
    Given a rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-4-axis-sim operation with a ball-nose cutter
    When I generate toolpaths for the setup
    And I enable surface cutting-speed and finish analysis for stock simulation
    And I run 4th-axis-rotary stock simulation
    Then stock simulation reports combined linear-and-rotary effective surface velocity along with dwell and speed-spike percentages

  Scenario: Enabling surface cutting-speed and finish analysis leaves remaining-stock metrology and collision diagnostics unchanged
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I generate toolpaths for the setup
    And I run setup stock simulation
    And I enable surface cutting-speed and finish analysis for stock simulation
    And I run setup stock simulation
    Then remaining-stock metrology and collision verification diagnostics match identically with and without surface finish analysis

  Scenario: Switching the 3D viewport between error, cutting-speed, and finish-estimate heatmaps updates the active display mode and legend cleanly
    Given an open desktop workspace
    And a completed stock simulation result
    When I switch the stock simulation viewport display between Error Heatmap, Cutting-Speed Heatmap, and Finish-Estimate Heatmap
    Then the 3D viewport updates its active stock heatmap mode and displays the matching scale legend without layout drift
