@automation
Feature: Local Automation Face-Anchored Sketch Authoring, Entity Operations, and Inspection
  As a CNC Machinist
  I want local automation to author face-anchored 3D sketches, manage individual sketch entities and sketch layers, inspect evaluated sketch geometry, and reject invalid indices or host faces
  So that automated CAM assistants can build associative sketches on 3D part faces predictably

  Scenario Outline: Local automation creates a face-anchored 3D sketch using a planar face origin mode
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I create a face-anchored sketch using origin mode <origin_mode> through local automation
    Then local automation reports a face-anchored sketch plane matching origin mode <origin_mode>
    And local automation reports a finite 3D plane origin on the host planar face

    Examples:
      | origin_mode         |
      | face-centroid       |
      | setup-wcs-projected |

  Scenario Outline: Local automation performs single-action sketch entity mutations
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a variable "rect_w" with an arbitrary value between 22 and 48
    And a variable "rect_h" with an arbitrary value between 16 and 36 that is not equal to $rect_w
    And an automation sketch containing two rectangular entities of width $rect_w mm and height $rect_h mm
    When I run automation sketch entity mutation <mutation>
    Then local automation confirms sketch entity mutation <mutation> on the current sketch state

    Examples:
      | mutation  |
      | add       |
      | update    |
      | duplicate |
      | reorder   |

  Scenario Outline: Local automation performs single-action sketch layer lifecycle mutations
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And two automation sketch layers exist in the project
    When I run automation sketch layer mutation <mutation>
    Then local automation confirms sketch layer mutation <mutation> on the current project state

    Examples:
      | mutation  |
      | duplicate |
      | reorder   |
      | update    |

  Scenario: Local automation sketch inspection reports entity counts, closed loops, and dimensions
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a variable "box_w" with an arbitrary value between 24 and 44
    And a variable "box_h" with an arbitrary value between 18 and 34 that is not equal to $box_w
    And an automation sketch containing two rectangular entities of width $box_w mm and height $box_h mm
    When I inspect the authored sketch through local automation
    Then local automation sketch inspection reports 2 entities and at least 1 closed region
    And local automation sketch inspection dimensions match $box_w mm width and $box_h mm height

  Scenario Outline: Local automation rejects invalid sketch authoring targets
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And two automation sketch layers exist in the project
    When I submit an automation sketch request with fault <fault>
    Then local automation rejects the sketch request for fault <fault>
    And the project sketch count remains unchanged at 2

    Examples:
      | fault                     |
      | out-of-range-entity-index |
      | out-of-range-sketch-index |
      | invalid-host-face-id      |
