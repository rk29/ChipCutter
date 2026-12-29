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
    And toolpaths have been generated for the setup
    When I enable surface cutting-speed and finish analysis for stock simulation
    And I run stock simulation
    Then stock simulation reports finite effective surface speed, rubbing-zone percentage, and estimated surface finish metrics
    And stock simulation flags low-speed center-tip rubbing on shallow surfaces cut near the ball-nose tip

  Scenario: Simultaneous 4th-axis rotary machining evaluates combined linear and rotary surface velocity for spikes and dwell zones
    Given a rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-4-axis-sim operation with a ball-nose cutter
    And toolpaths have been generated for the setup
    When I enable surface cutting-speed and finish analysis for stock simulation
    And I run stock simulation
    Then stock simulation reports combined linear-and-rotary effective surface velocity
    And stock simulation reports finite dwell and speed-spike percentages

  Scenario: Enabling surface cutting-speed and finish analysis leaves remaining-stock metrology and collision diagnostics unchanged
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And toolpaths have been generated for the setup
    And a baseline setup stock simulation has completed without surface finish analysis
    When I enable surface cutting-speed and finish analysis for stock simulation
    And I run stock simulation
    Then remaining-stock metrology matches identically with surface finish analysis enabled
    And collision verification diagnostics match identically with surface finish analysis enabled

  Scenario Outline: Switching the 3D viewport to the <mode> stock heatmap updates the active mode and legend without layout drift
    Given an open desktop workspace
    And a completed stock simulation result
    When I switch the stock simulation viewport display to the <mode> heatmap
    Then the 3D viewport displays the <mode> stock heatmap and matching scale legend within 1 px layout stability

    Examples:
      | mode           |
      | error          |
      | cutting-speed  |
      | surface-finish |
