@ignore @cad @mesh @cam
Feature: STL Triangle Mesh 2.5D Feature Extraction and Machining
  As a CNC Machinist
  I want imported STL triangle meshes of prismatic parts to automatically detect selectable flat Z-planes, internal cylindrical holes, external cylindrical bosses, and outer silhouettes
  So that I can inspect and machine STL models with fast 2.5D strategies and vertical-face open pockets without converting to STEP

  Scenario: Importing a prismatic STL mesh detects flat Z-planes, internal holes, external bosses, and outer silhouette edges
    Given a variable "bore_dia" with an arbitrary value between 6.0 and 12.0
    And a variable "boss_dia" with an arbitrary value between 14.0 and 22.0
    And a prismatic STL triangle mesh file on disk with a top flat plane, a pocket floor, an internal cylindrical hole of diameter $bore_dia mm, and an external cylindrical boss of diameter $boss_dia mm
    When I import the prismatic STL mesh into the project
    And I inspect the imported model feature summary
    Then the model feature summary reports at least 3 planar horizontal faces
    And the model feature summary reports an internal cylindrical hole of diameter $bore_dia mm within 0.05 mm
    And the model feature summary reports an external cylindrical boss of diameter $boss_dia mm within 0.05 mm
    And the model feature summary reports a closed outer silhouette with selectable edges

  Scenario Outline: Running a <strategy> 2.5D operation directly on an imported prismatic STL mesh removes target stock without gouging
    Given an imported prismatic-pocket-and-holes STL triangle mesh model
    And a 3-axis setup with rectangular-box stock
    And a <strategy> operation targeting the detected STL mesh feature with a <cutter> cutter
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the <strategy> operation on the STL mesh generates a non-empty cutting toolpath
    And simulated stock matches the targeted STL mesh feature region within geometric tolerance
    And setup stock simulation reports zero critical-crashes-or-gouges

    Examples:
      | strategy   | cutter       |
      | facing     | face-mill    |
      | 2d-pocket  | flat-endmill |
      | 2d-contour | flat-endmill |
      | drill-bore | twist-drill  |

  Scenario: Selecting the rounded cylindrical end face of an imported STL bar for an open 2D pocket clears the bar end without gouging
    Given an imported rounded-end-bar STL triangle mesh model
    And a 3-axis setup with rectangular-box stock enclosing the bar
    And a 2d-pocket operation with a flat-endmill cutter selecting the detected convex vertical cylindrical end face
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the vertical-face open pocket enters from free air outside the stock boundary
    And simulated stock removes both rectangular bar-end corners past arc tangency with zero residual corner cusps
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: Rotating and patterning an imported prismatic STL mesh preserves its selectable 2.5D planar faces and cylindrical holes
    Given a variable "pitch_x" with an arbitrary value between 45.0 and 65.0
    And an imported prismatic-pocket-and-holes STL triangle mesh model
    And a 3-axis setup with a 90-degree rotated placement and a 2-column rectangular pattern spaced $pitch_x mm along X
    And a drill-bore operation targeting the detected STL mesh cylindrical holes with a twist-drill cutter
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the drill-bore toolpath drills matching holes on both patterned STL instances spaced $pitch_x mm apart within 0.05 mm
    And setup stock simulation reports zero critical-crashes-or-gouges
